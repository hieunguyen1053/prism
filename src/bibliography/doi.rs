//! Fetch only public CSL metadata. Never forward application credentials or
//! follow a DOI redirect into a publisher's website.
use super::*;
use anyhow::bail;
use reqwest::header::{ACCEPT, LOCATION};
use serde_json::Value;
use std::io::Read;
use url::Url;

pub const SOURCE: &str = "DOI";

pub fn normalize(input: &str) -> Result<String> {
    let input = input.trim();
    let lower = input.to_ascii_lowercase();
    let id = if lower.starts_with("http://") || lower.starts_with("https://") {
        let url = Url::parse(input)?;
        ensure!(
            matches!(url.host_str(), Some("doi.org" | "dx.doi.org"))
                && url.username().is_empty()
                && url.password().is_none()
                && url.port().is_none(),
            "Paste a DOI or a doi.org link."
        );
        percent_encoding::percent_decode_str(url.path().trim_start_matches('/'))
            .decode_utf8()?
            .to_ascii_lowercase()
    } else {
        lower
            .strip_prefix("doi:")
            .unwrap_or(&lower)
            .trim()
            .to_owned()
    };
    static VALID: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^10\.[0-9]{4,9}/[^\s\\{}]+$").unwrap());
    ensure!(
        id.len() <= 1024
            && VALID.is_match(&id)
            && !id.chars().any(char::is_control)
            && id.split('/').all(|p| !matches!(p, "" | "." | "..")),
        "Enter a DOI such as 10.1145/359545.359563."
    );
    Ok(id)
}

fn registry(url: &Url) -> bool {
    url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && matches!(
            url.host_str(),
            Some(
                "doi.org"
                    | "api.crossref.org"
                    | "data.crosscite.org"
                    | "data.datacite.org"
                    | "api.datacite.org"
            )
        )
}

pub fn fetch(id: &str) -> Result<Value> {
    let mut url = Url::parse("https://doi.org/")?;
    url.path_segments_mut()
        .unwrap()
        .pop_if_empty()
        .extend(id.split('/'));
    let client = crate::net::client()?;
    for _ in 0..5 {
        ensure!(
            registry(&url),
            "The DOI did not resolve to a supported metadata provider."
        );
        let response = client
            .get(url.clone())
            .header(ACCEPT, "application/vnd.citationstyles.csl+json")
            .timeout(std::time::Duration::from_secs(15))
            .send()
            .context("Could not contact the DOI service. Check your connection and retry.")?;
        if response.status().is_redirection() {
            url = url.join(
                response
                    .headers()
                    .get(LOCATION)
                    .context("Missing DOI redirect.")?
                    .to_str()?,
            )?;
            continue;
        }
        ensure!(
            response.status().is_success(),
            "The DOI service returned {}. Check the DOI and retry.",
            response.status()
        );
        let mut data = Vec::new();
        response.take(1_048_577).read_to_end(&mut data)?;
        ensure!(data.len() <= 1_048_576, "DOI metadata exceeds 1 MiB.");
        return serde_json::from_slice(&data)
            .context("The DOI service did not return a bibliographic record.");
    }
    bail!("Too many DOI redirects.")
}

fn scalar(value: &Value) -> String {
    match value {
        Value::String(s) => s.split_whitespace().collect::<Vec<_>>().join(" "),
        Value::Number(n) => n.to_string(),
        Value::Array(a) if !a.is_empty() => scalar(&a[0]),
        _ => String::new(),
    }
}

fn escaped(value: &str) -> String {
    let mut s = String::new();
    for c in value.chars() {
        match c {
            '\\' => s.push_str(r"\textbackslash{}"),
            '{' | '}' | '%' | '#' | '&' | '$' | '_' => {
                s.push('\\');
                s.push(c)
            }
            '^' => s.push_str(r"\textasciicircum{}"),
            '~' => s.push_str(r"\textasciitilde{}"),
            c if c.is_control() => s.push(' '),
            _ => s.push(c),
        }
    }
    s
}

pub struct Proposal {
    pub id: String,
    pub suggested: String,
    kind: &'static str,
    fields: Vec<(&'static str, String)>,
}

impl Proposal {
    pub fn from_metadata(id: &str, data: &Value) -> Result<Self> {
        let returned = scalar(&data["DOI"]);
        ensure!(
            normalize(&returned).ok().as_deref() == Some(id),
            "The response did not identify the requested DOI."
        );
        let title = scalar(&data["title"]);
        ensure!(!title.is_empty(), "The DOI service returned no title.");
        let authors = data["author"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|a| {
                let family = scalar(&a["family"]);
                let given = scalar(&a["given"]);
                if family.is_empty() {
                    scalar(&a["literal"])
                } else if given.is_empty() {
                    family
                } else {
                    format!("{family}, {given}")
                }
            })
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>();
        let year = scalar(&data["issued"]["date-parts"][0][0]);
        let mut stem = authors
            .first()
            .map(|s| s.split(',').next().unwrap_or_default())
            .unwrap_or("doi")
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .take(24)
            .collect::<String>();
        if stem.is_empty() {
            stem = "doi".into()
        }
        let suffix = if year.len() == 4 && year.bytes().all(|b| b.is_ascii_digit()) {
            year.clone()
        } else {
            id.chars()
                .filter(|c| c.is_ascii_alphanumeric())
                .rev()
                .take(8)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect()
        };
        let kind = match data["type"].as_str().unwrap_or_default() {
            "article-journal" | "journal-article" | "article" => "article",
            "book" => "book",
            "paper-conference" | "proceedings-article" => "inproceedings",
            "chapter" | "book-chapter" => "incollection",
            _ => "misc",
        };
        let fields = vec![
            ("title", title),
            ("author", authors.join(" and ")),
            ("year", year),
            (
                if kind == "article" {
                    "journal"
                } else {
                    "booktitle"
                },
                scalar(&data["container-title"]),
            ),
            ("volume", scalar(&data["volume"])),
            ("number", scalar(&data["issue"])),
            ("pages", scalar(&data["page"])),
            ("publisher", scalar(&data["publisher"])),
            ("doi", id.to_owned()),
        ];
        Ok(Self {
            id: id.into(),
            suggested: format!("{stem}{suffix}"),
            kind,
            fields,
        })
    }

    pub fn record(&self, key: &str) -> Result<Record> {
        ensure!(
            (1..=128).contains(&key.len())
                && key
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_:.-+".contains(&b)),
            "Choose a short key with letters, numbers or _:.-+"
        );
        let fields = self
            .fields
            .iter()
            .filter(|(_, s)| !s.is_empty())
            .map(|(name, value)| format!("  {name} = {{{}}}", escaped(value)))
            .collect::<Vec<_>>()
            .join(",\n");
        let raw = format!("@{}{{{key},\n{fields}\n}}", self.kind);
        let r = records(SOURCE, &raw, false)
            .pop()
            .context("Could not construct a BibTeX entry.")?;
        ensure!(r.raw == raw, "Malformed metadata.");
        Ok(r)
    }
}

fn doi_value(record: &Record) -> Option<String> {
    let field = fields(&record.raw).remove("doi")?;
    normalize(
        &field
            .replace("\\_", "_")
            .replace("\\%", "%")
            .replace("\\#", "#")
            .replace("\\&", "&"),
    )
    .ok()
}

#[derive(Default)]
pub struct Existing {
    keys: BTreeMap<String, String>,
    ids: BTreeMap<String, (String, String)>,
}

impl Existing {
    pub fn new(records: Vec<Record>) -> Self {
        let mut index = Self::default();
        for r in records {
            if let Some(id) = doi_value(&r) {
                index.ids.insert(id, (r.origin.clone(), r.key.clone()));
            }
            index.keys.insert(r.key, r.origin);
        }
        index
    }
    pub fn check(&self, candidate: &Record) -> Result<()> {
        let id = doi_value(candidate).context("Invalid DOI field.")?;
        if let Some((path, key)) = self.ids.get(&id) {
            bail!("This DOI is already in {path} as {key}.");
        }
        if let Some(path) = self.keys.get(&candidate.key) {
            bail!(
                "Key {} is already in {path}. Choose a different key.",
                candidate.key
            );
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn links_input_and_registry_boundaries() -> Result<()> {
        assert_eq!(
            normalize(" doi:10.1234/Ab_C ")?,
            normalize("https://dx.doi.org/10.1234%2Fab_C?ref=abc#page")?
        );
        for bad in [
            "",
            "10.2/a",
            "not/a/doi",
            "10.1234/a b",
            "https://example.com/10.1234/abc",
            "10.1234/../abc",
        ] {
            assert!(normalize(bad).is_err())
        }
        for url in [
            "http://doi.org/a",
            "https://example.org/",
            "https://api.crossref.org.evil.test/a",
            "https://user@doi.org/",
        ] {
            assert!(!registry(&Url::parse(url)?))
        }
        Ok(())
    }
    #[test]
    fn safe_metadata_and_duplicate_detection() -> Result<()> {
        let data = serde_json::json!({"DOI":"10.1234/B_a","type":"article-journal","author":[{"family":"Trần","given":"Hà"}],"title":"A & B } \\input{x} 25%","issued":{"date-parts":[[2023]]}});
        let p = Proposal::from_metadata("10.1234/b_a", &data)?;
        assert!(Proposal::from_metadata("10.1234/different", &data).is_err());
        assert!(p.record("x, bad").is_err());
        let r = p.record("Tran23")?;
        assert!(
            r.raw.contains("Trần, Hà")
                && r.raw.contains(r"A \& B \} \textbackslash{}input\{x\} 25\%")
        );
        let original = "@book{x,doi={https://doi.org/10.1234/B_A}}";
        assert!(
            Existing::new(records("a.bib", original, false))
                .check(&r)
                .is_err()
        );
        assert!(
            Existing::new(records("a.bib", "@book{Tran23,title={Other}}", false))
                .check(&r)
                .is_err()
        );
        let appended = append(original, &r);
        assert!(appended.starts_with(original));
        assert_eq!(records("a.bib", &appended, false).len(), 2);
        Ok(())
    }
    #[test]
    #[ignore = "contacts the public DOI resolver"]
    fn live_sample_when_requested() -> Result<()> {
        let id = normalize("https://doi.org/10.1145/359545.359563")?;
        let proposal = Proposal::from_metadata(&id, &fetch(&id)?)?;
        assert_eq!(proposal.suggested, "Lamport1978");
        Ok(())
    }
}
