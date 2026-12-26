use super::{KEY, ROOT, auth, enc, net};
use crate::bibliography;
use anyhow::{Context, Result, bail, ensure};
use reqwest::blocking::Response;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use std::{
    collections::BTreeSet,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use zeroize::Zeroizing;

/// IDs are namespaced. A group and the owner's personal library may have the same numeric ID.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Library {
    pub id: String,
    pub name: String,
}

impl Library {
    pub fn personal(owner: &str) -> Self {
        Self {
            id: format!("user:{owner}"),
            name: "My Library".into(),
        }
    }

    pub fn label(&self) -> &str {
        if self.id.starts_with("user:") {
            tr!("zotero.mine")
        } else {
            &self.name
        }
    }

    fn prefix(&self, owner: &str) -> Result<String> {
        let (kind, id) = self.id.split_once(':').context("Invalid Zotero library")?;
        ensure!(
            !id.is_empty() && id.bytes().all(|c| c.is_ascii_digit()),
            "Invalid Zotero library ID"
        );
        match kind {
            "user" if id == owner => Ok(format!("/users/{id}")),
            "group" => Ok(format!("/groups/{id}")),
            _ => bail!("This Zotero library is unavailable."),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Paper {
    pub library_id: String,
    pub item_key: String,
    pub bibtex: String,
    pub title: String,
    pub authors: Vec<String>,
    pub date: String,
    pub publication: String,
    pub doi: String,
    pub url: String,
    #[serde(rename = "abstract")]
    pub summary: String,
}

impl Paper {
    fn parse(library: &Library, item: &Value) -> Result<Option<Self>> {
        let data = &item["data"];
        let field = |name: &str| data[name].as_str().unwrap_or_default().to_owned();
        if matches!(
            data["itemType"].as_str(),
            Some("attachment" | "note" | "annotation")
        ) {
            return Ok(None);
        }
        let key = item["key"]
            .as_str()
            .context("Zotero returned an item without a key")?;
        validate_item_key(key)?;
        let bibtex = item["bibtex"]
            .as_str()
            .context("Missing Zotero BibTeX")?
            .trim();
        let records = bibliography::records("", bibtex, true);
        ensure!(
            records.len() == 1 && records[0].raw == bibtex && !bibtex.contains('\0'),
            "Invalid Zotero BibTeX for item {key}"
        );
        let authors = data["creators"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|a| a["creatorType"] == "author")
            .map(|a| {
                a["name"].as_str().map(String::from).unwrap_or_else(|| {
                    format!(
                        "{} {}",
                        a["firstName"].as_str().unwrap_or(""),
                        a["lastName"].as_str().unwrap_or("")
                    )
                    .trim()
                    .to_owned()
                })
            })
            .filter(|s| !s.is_empty())
            .collect();
        Ok(Some(Self {
            library_id: library.id.clone(),
            item_key: key.into(),
            bibtex: bibliography::citation_export(bibtex),
            title: field("title"),
            authors,
            date: field("date"),
            publication: field("publicationTitle"),
            doi: field("DOI"),
            url: field("url"),
            summary: field("abstractNote"),
        }))
    }

    pub fn record(&self, library: &Library) -> Option<bibliography::Record> {
        bibliography::records(library.label(), &self.bibtex, true).pop()
    }
}

fn validate_item_key(key: &str) -> Result<()> {
    ensure!(
        (1..=32).contains(&key.len()) && key.bytes().all(|c| c.is_ascii_alphanumeric()),
        "Invalid Zotero item key"
    );
    Ok(())
}

// The API limits simultaneous requests and can ask all callers to back off, even on HTTP 200.
#[derive(Default)]
struct Throttle {
    running: usize,
    retry: Option<Instant>,
    failures: u32,
}
static THROTTLE: Mutex<Throttle> = Mutex::new(Throttle {
    running: 0,
    retry: None,
    failures: 0,
});
struct Permit;
impl Permit {
    fn acquire() -> Result<Self> {
        let mut state = THROTTLE.lock().unwrap();
        ensure!(
            state.retry.is_none_or(|t| t <= Instant::now()),
            "Zotero asked Prism to pause. Please try again shortly."
        );
        ensure!(state.running < 4, "Zotero is busy. Please retry.");
        state.running += 1;
        Ok(Permit)
    }
    fn response(&self, res: &Response) {
        let mut state = THROTTLE.lock().unwrap();
        let mut delay = ["Backoff", "Retry-After"]
            .iter()
            .filter_map(|h| res.headers().get(*h)?.to_str().ok()?.parse::<u32>().ok())
            .max();
        if res.status().as_u16() == 429 {
            state.failures = (state.failures + 1).min(8);
            delay.get_or_insert(1 << state.failures);
        } else if res.status().is_success() {
            state.failures = 0;
        }
        if let Some(seconds) = delay {
            let retry = Instant::now() + Duration::from_secs(seconds.into());
            state.retry = state.retry.max(Some(retry));
        }
    }
}
impl Drop for Permit {
    fn drop(&mut self) {
        THROTTLE.lock().unwrap().running -= 1;
    }
}

pub struct Client {
    root: String,
    owner: String,
    key: Zeroizing<String>,
    http: reqwest::blocking::Client,
}

impl Client {
    pub fn new(owner: &str) -> Result<Self> {
        #[cfg(feature = "visual-tests")]
        if let Ok(dir) = crate::exercise::sandbox() {
            // GUI fixtures can never read real credentials or reach the live API.
            let endpoint = std::fs::read_to_string(dir.join("url"))?;
            let url = url::Url::parse(endpoint.trim())?;
            ensure!(
                url.host_str() == Some("127.0.0.1") && url.scheme() == "http" && owner == "42",
                "Expected test library"
            );
            let mut client = Self::with_key(owner, "zotero-fixture-only".into())?;
            client.root = url.join("/zotero")?.to_string();
            return Ok(client);
        }
        let key = auth::secret(KEY)?.context("Connect your Zotero account")?;
        Self::with_key(owner, key)
    }

    pub(super) fn with_key(owner: &str, key: String) -> Result<Self> {
        Ok(Self {
            root: ROOT.into(),
            owner: owner.into(),
            key: Zeroizing::new(key),
            http: net::client()?,
        })
    }

    // Hold a slot until the body, including large pages of BibTeX, has arrived.
    fn get(&self, endpoint: &str) -> Result<(Response, Permit)> {
        let permit = Permit::acquire()?;
        let mut key = reqwest::header::HeaderValue::from_str(self.key.as_str())?;
        key.set_sensitive(true);
        let res = self
            .http
            .get(format!("{}{endpoint}", self.root))
            .header("Zotero-API-Key", key)
            .header("Zotero-API-Version", "3")
            .send()
            .map_err(|e| e.without_url())?;
        permit.response(&res);
        ensure!(
            res.status().is_success(),
            "Zotero returned HTTP {}",
            res.status()
        );
        Ok((res, permit))
    }

    pub(super) fn json<T: DeserializeOwned>(&self, endpoint: &str) -> Result<T> {
        let (response, _permit) = self.get(endpoint)?;
        Ok(response.json().map_err(|e| e.without_url())?)
    }

    fn pages(
        &self,
        endpoint: &str,
        cancel: &AtomicBool,
        mut visit: impl FnMut(Value) -> Result<()>,
    ) -> Result<()> {
        let mut offset = 0;
        let mut previous = None;
        loop {
            ensure!(!cancel.load(Ordering::Relaxed), "Cancelled");
            let (res, permit) = self.get(&format!("{endpoint}&start={offset}&limit=100"))?;
            let header = |name: &str| {
                res.headers()
                    .get(name)
                    .and_then(|v| v.to_str().ok()?.parse::<usize>().ok())
            };
            let version = header("Last-Modified-Version");
            let total = header("Total-Results");
            ensure!(
                previous.is_none_or(|old| old == (version, total)),
                "The Zotero library changed while downloading. Refresh again."
            );
            previous = Some((version, total));
            let items = res.json::<Vec<Value>>().map_err(|e| e.without_url())?;
            drop(permit);
            ensure!(!cancel.load(Ordering::Relaxed), "Cancelled");
            let count = items.len();
            offset += count;
            ensure!(offset <= 500_000, "Too many items for one import");
            for item in items {
                visit(item)?;
            }
            match total {
                Some(n) if offset == n => return Ok(()),
                Some(n) => ensure!(
                    offset < n && count > 0,
                    "Incomplete Zotero download. Refresh again."
                ),
                None if count < 100 => return Ok(()),
                _ => {}
            }
        }
    }

    pub fn libraries(&self, cancel: &AtomicBool) -> Result<Vec<Library>> {
        let personal = Library::personal(&self.owner);
        let prefix = personal.prefix(&self.owner)?;
        let mut libraries = vec![personal];
        self.pages(&format!("{prefix}/groups?format=json"), cancel, |group| {
            let id = group["id"].as_u64().context("Missing Zotero group ID")?;
            let name = group["data"]["name"]
                .as_str()
                .context("Missing Zotero group name")?;
            libraries.push(Library {
                id: format!("group:{id}"),
                name: name.to_owned(),
            });
            Ok(())
        })?;
        libraries[1..].sort_by_key(|l| l.name.to_lowercase());
        Ok(libraries)
    }

    pub fn search(&self, library: &Library, query: &str, limit: usize) -> Result<Vec<Paper>> {
        let query = query.trim();
        ensure!(
            !query.is_empty() && query.len() <= 512,
            "Enter a short Zotero search term."
        );
        let prefix = library.prefix(&self.owner)?;
        let path = format!(
            "{prefix}/items/top?format=json&include=data,bibtex&qmode=titleCreatorYear&q={}&limit={}",
            enc(query),
            limit.clamp(1, 100)
        );
        let items = self.json::<Vec<Value>>(&path)?;
        items
            .iter()
            .filter_map(|item| Paper::parse(library, item).transpose())
            .collect()
    }

    pub fn item(&self, library: &Library, key: &str) -> Result<Paper> {
        validate_item_key(key)?;
        let prefix = library.prefix(&self.owner)?;
        let item: Value = self.json(&format!(
            "{prefix}/items/{key}?format=json&include=data,bibtex"
        ))?;
        ensure!(item["key"] == key, "Unexpected Zotero item");
        Paper::parse(library, &item)?.context("Choose a bibliographic item")
    }

    pub fn download(&self, library: &Library, cancel: &AtomicBool) -> Result<String> {
        let prefix = library.prefix(&self.owner)?;
        let mut text = String::new();
        let mut keys = BTreeSet::new();
        let endpoint = format!(
            "{prefix}/items/top?format=json&include=data,bibtex&sort=dateAdded&direction=asc"
        );
        self.pages(&endpoint, cancel, |item| {
            if let Some(paper) = Paper::parse(library, &item)? {
                let record = paper.record(library).context("Missing citation key")?;
                ensure!(
                    keys.insert(record.key.clone()),
                    "Duplicate Zotero citation key {}. Assign a unique key before refreshing.",
                    record.key
                );
                if !text.is_empty() {
                    text.push('\n');
                }
                text.push_str(&paper.bibtex);
                text.push('\n');
            }
            Ok(())
        })?;
        Ok(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
        thread,
    };

    fn paper(key: &str) -> Value {
        json!({"key":key, "data":{"itemType":"journalArticle","title":"Trần & Lee",
            "creators":[{"creatorType":"author","firstName":"Anh","lastName":"Trần"}],
            "publicationTitle":"Test Journal","abstractNote":"Example abstract", "date":"2026",
            "DOI":"10.1234/abc","url":"https://example.com/test","extra":"PRIVATE"},
            "bibtex":format!("@article{{{key},title={{Trần & Lee}}}}")})
    }
    fn mock(
        pages: Vec<(usize, usize, Value)>,
    ) -> Result<(Client, thread::JoinHandle<Vec<String>>)> {
        let server = TcpListener::bind("127.0.0.1:0")?;
        let mut client = Client::with_key("42", "fake-test-key".into())?;
        client.root = format!("http://{}", server.local_addr()?);
        let handle = thread::spawn(move || {
            let mut paths = vec![];
            for (version, total, items) in pages {
                let (mut socket, _) = server.accept().unwrap();
                let mut lines = BufReader::new(&socket).lines().map(Result::unwrap);
                let path = lines.next().unwrap();
                assert!(!path.contains("fake-test-key"));
                let headers = lines
                    .take_while(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join("\n")
                    .to_lowercase();
                assert!(headers.contains("zotero-api-key: fake-test-key"));
                assert!(headers.contains("zotero-api-version: 3"));
                paths.push(path);
                let body = items.to_string();
                write!(socket,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nConnection: close\r\nLast-Modified-Version: {version}\r\nTotal-Results: {total}\r\nContent-Length: {}\r\n\r\n{body}",body.len()).unwrap();
            }
            paths
        });
        Ok((client, handle))
    }

    #[test]
    fn groups_search_metadata_and_complete_snapshot() -> Result<()> {
        let (client, requests) = mock(vec![
            (1, 1, json!([{"id":42,"data":{"name":"Team"}}])),
            (1, 1, json!([paper("ABC")])),
            (1, 1, paper("ABC")),
            (
                2,
                3,
                json!([paper("ABC"),{"data":{"itemType":"attachment"}}]),
            ),
            (2, 3, json!([paper("DEF")])),
        ])?;
        let cancel = AtomicBool::new(false);
        let libraries = client.libraries(&cancel)?;
        assert_eq!(libraries[0].id, "user:42");
        assert_eq!(libraries[1].id, "group:42");
        let results = client.search(&libraries[1], "Trần & Lee", 10)?;
        assert_eq!(results[0].authors, ["Anh Trần"]);
        let item = client.item(&libraries[1], "ABC")?;
        assert_eq!(item.summary, "Example abstract");
        assert!(!serde_json::to_string(&item)?.contains("PRIVATE"));
        let doc = client.download(&libraries[0], &cancel)?;
        assert_eq!(doc.matches("@article").count(), 2);
        let paths = requests.join().unwrap();
        assert!(paths[0].starts_with("GET /users/42/groups?"));
        assert!(
            paths[1].contains("/groups/42/items/top?")
                && paths[1].contains("q=Tr%E1%BA%A7n%20%26%20Lee")
        );
        assert!(paths[2].contains("/groups/42/items/ABC?"));
        assert!(paths[4].contains("start=2"));
        Ok(())
    }

    #[test]
    fn excludes_private_export_fields_from_cache_import_and_agent() -> Result<()> {
        let library = Library::personal("42");
        let mut data = paper("ABC");
        data["bibtex"] = json!(
            r#"@article{abc,
            file={Private:document.pdf}, title={A {Nested, Title}},
            NOTE="Private, text", annote={Private {annotation}},
            author={Trần, Anh}, extra={Private}
        }"#
        );
        let result = Paper::parse(&library, &data)?.unwrap();
        assert!(
            !serde_json::to_string(&result)?
                .to_lowercase()
                .contains("private")
        );
        let record = result.record(&library).unwrap();
        assert_eq!(record.author, "Trần, Anh");
        assert_eq!(record.title, "A Nested, Title");
        Ok(())
    }

    #[test]
    #[ignore = "contacts a public Zotero test bibliography"]
    fn live_public_zotero_search_and_item() -> Result<()> {
        // Use the public Syriaca.org test bibliography and an empty key.
        // Never consult a signed-in user's account or project, even on opt-in.
        let client = Client::with_key("", String::new())?;
        let library = Library {
            id: "group:392292".into(),
            name: "Public test bibliography".into(),
        };
        let result = client
            .search(&library, "Acta", 1)?
            .pop()
            .context("No public test result")?;
        let item = client.item(&library, &result.item_key)?;
        assert!(!item.title.is_empty());
        assert_eq!(item.title, result.title);
        let record = item.record(&library).context("Invalid BibTeX export")?;
        assert!(!record.key.is_empty() && !record.title.is_empty());
        Ok(())
    }

    #[test]
    fn incomplete_changed_and_invalid_downloads_are_rejected() -> Result<()> {
        let lib = Library::personal("42");
        for second in [
            (2, 2, json!([paper("B")])),
            (1, 2, json!([])),
            (1, 2, json!([paper("A")])),
        ] {
            let (client, handle) = mock(vec![(1, 2, json!([paper("A")])), second])?;
            assert!(client.download(&lib, &false.into()).is_err());
            handle.join().unwrap();
        }
        let client = Client::with_key("42", "unused".into())?;
        assert!(client.download(&lib, &true.into()).is_err());
        assert!(client.search(&Library::personal("43"), "a", 1).is_err());
        assert!(client.item(&lib, "../xyz").is_err());
        assert!(Paper::parse(&lib, &json!({"key":"ABC","data":{"itemType":"note"}}))?.is_none());
        assert!(
            Paper::parse(
                &lib,
                &json!({"key":"ABC","bibtex":"@article{ok,} @book{other,}"})
            )
            .is_err()
        );
        Ok(())
    }
}
