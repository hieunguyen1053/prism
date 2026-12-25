use crate::{auth, net, storage::Settings};
use anyhow::{Context, Result, ensure};
use base64::Engine;
use hmac::{Hmac, Mac};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha1::Sha1;
use std::{
    collections::BTreeMap,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use zeroize::Zeroizing;

const ROOT: &str = "https://api.zotero.org";
const KEY: &str = "zotero";
const ESCAPE: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');
fn enc(s: &str) -> String {
    utf8_percent_encode(s, ESCAPE).to_string()
}

fn signed_header(
    endpoint: &str,
    secret: &str,
    token_secret: &str,
    params: &[(&str, &str)],
) -> Result<String> {
    let mut p = params
        .iter()
        .map(|(k, v)| (enc(k), enc(v)))
        .collect::<Vec<_>>();
    p.sort();
    let params = p
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("&");
    let data = format!("POST&{}&{}", enc(endpoint), enc(&params));
    let key = format!("{}&{}", enc(secret), enc(token_secret));
    let mut mac = Hmac::<Sha1>::new_from_slice(key.as_bytes())?;
    mac.update(data.as_bytes());
    let signature = base64::engine::general_purpose::STANDARD.encode(mac.finalize().into_bytes());
    p.push(("oauth_signature".to_string(), enc(&signature)));
    Ok(format!(
        "OAuth {}",
        p.iter()
            .map(|(k, v)| format!("{k}=\"{v}\""))
            .collect::<Vec<_>>()
            .join(", ")
    ))
}
fn exchange(
    endpoint: &str,
    key: &str,
    secret: &str,
    token_secret: &str,
    extras: &[(&str, &str)],
) -> Result<net::Params> {
    let timestamp = chrono::Utc::now().timestamp().to_string();
    let nonce = net::random();
    let mut params = vec![
        ("oauth_consumer_key", key),
        ("oauth_signature_method", "HMAC-SHA1"),
        ("oauth_version", "1.0"),
        ("oauth_timestamp", &timestamp),
        ("oauth_nonce", &nonce),
    ];
    params.extend_from_slice(extras);
    let header = signed_header(endpoint, secret, token_secret, &params)?;
    let response = net::client()?
        .post(endpoint)
        .header("Authorization", header)
        .send()?;
    ensure!(
        response.status().is_success(),
        "Zotero authorization failed ({})",
        response.status()
    );
    Ok(url::form_urlencoded::parse(&response.bytes()?)
        .into_owned()
        .collect())
}
pub fn oauth(cancel: Arc<AtomicBool>) -> Result<Connection> {
    let key = std::env::var("ZOTERO_CONSUMER_KEY")
        .context("Set ZOTERO_CONSUMER_KEY or use a Zotero API key.")?;
    let secret = std::env::var("ZOTERO_CONSUMER_SECRET")
        .context("Set ZOTERO_CONSUMER_SECRET or use a Zotero API key.")?;
    let callback = net::Callback::bind("/callback")?;
    let init = exchange(
        "https://www.zotero.org/oauth/request",
        &key,
        &secret,
        "",
        &[("oauth_callback", &callback.uri)],
    )?;
    let token = init.get("oauth_token").context("Missing request token")?;
    let tmp = init
        .get("oauth_token_secret")
        .context("Missing temporary secret")?;
    ensure!(!cancel.load(Ordering::Relaxed), "Cancelled");
    auth::open_browser(&format!(
        "https://www.zotero.org/oauth/authorize?oauth_token={}&name=Prism&library_access=1&notes_access=0&write_access=0&all_groups=read",
        enc(token)
    ))?;
    let granted = callback.wait("oauth_token", token, cancel.clone())?;
    let verifier = granted
        .get("oauth_verifier")
        .context("Missing Zotero verifier")?;
    let response = exchange(
        "https://www.zotero.org/oauth/access",
        &key,
        &secret,
        tmp,
        &[("oauth_token", token), ("oauth_verifier", verifier)],
    )?;
    ensure!(!cancel.load(Ordering::Relaxed), "Cancelled");
    connect(
        response
            .get("oauth_token_secret")
            .context("Missing Zotero API key")?,
    )
}
fn get(key: &str, endpoint: &str) -> Result<reqwest::blocking::Response> {
    let res = net::client()?
        .get(format!("{ROOT}{endpoint}"))
        .header("Zotero-API-Key", key)
        .header("Zotero-API-Version", "3")
        .send()?;
    ensure!(
        res.status().is_success(),
        "Zotero returned HTTP {}",
        res.status()
    );
    Ok(res)
}
pub struct Connection {
    user: (String, String),
    key: Zeroizing<String>,
}

impl Connection {
    // Commit only after the UI confirms this request still belongs to the
    // current account. Discarding a cancelled request leaves the saved credential alone.
    pub fn save(self, settings: &mut Settings) -> Result<()> {
        auth::store_new(KEY, &self.key)?;
        settings.zotero_user = Some(self.user);
        settings.zotero_session_only = auth::temporary(KEY);
        Ok(())
    }
}

pub fn connect(key: &str) -> Result<Connection> {
    let key = key.trim();
    ensure!(!key.is_empty(), "Enter a Zotero API key");
    let res: Value = get(key, "/keys/current")?.json()?;
    let id = res["userID"]
        .as_u64()
        .context("Zotero did not return a user ID")?
        .to_string();
    let name = res["username"].as_str().unwrap_or(&id).to_string();
    Ok(Connection {
        user: (id, name),
        key: Zeroizing::new(key.to_owned()),
    })
}
pub fn expire_session(settings: &mut Settings) {
    if settings.zotero_session_only && !auth::temporary(KEY) {
        settings.zotero_user = None;
        settings.zotero_session_only = false;
    }
}
pub fn disconnect(settings: &mut Settings) -> Result<()> {
    settings.zotero_user = None;
    settings.zotero_session_only = false;
    auth::set_secret(KEY, None)
}

#[derive(Clone)]
pub struct Collection {
    pub key: String,
    pub name: String,
    pub count: usize,
}
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Synced {
    pub name: String,
    pub file: String,
    pub version: u64,
    pub entries: BTreeMap<String, String>,
}
struct Page {
    version: Option<u64>,
    total: Option<usize>,
    items: Vec<Value>,
}
fn pages(mut page: impl FnMut(usize) -> Result<Page>) -> Result<(u64, Vec<Value>)> {
    let mut items = Vec::new();
    let mut version = None;
    let mut total = None;
    loop {
        let batch = page(items.len())?;
        if items.is_empty() {
            version = batch.version;
            total = batch.total;
        } else {
            ensure!(
                batch.version == version && batch.total == total,
                "The Zotero library changed while downloading. Please sync again."
            );
        }
        let count = batch.items.len();
        items.extend(batch.items);
        ensure!(items.len() <= 500000, "Too many items for one import");
        match total {
            Some(n) if n == items.len() => break,
            Some(n) => ensure!(
                n > items.len() && count > 0,
                "Incomplete Zotero download. Please sync again."
            ),
            None if count < 100 => break,
            _ => {}
        }
    }
    Ok((version.unwrap_or_default(), items))
}
fn fetch(endpoint: &str, cancel: &AtomicBool) -> Result<(u64, Vec<Value>)> {
    ensure!(!cancel.load(Ordering::Relaxed), "Cancelled");
    let key = auth::secret(KEY)?.context("Connect your Zotero account")?;
    pages(|offset| {
        ensure!(!cancel.load(Ordering::Relaxed), "Cancelled");
        let res = get(&key, &format!("{endpoint}&start={offset}&limit=100"))?;
        let version = res
            .headers()
            .get("Last-Modified-Version")
            .and_then(|s| s.to_str().ok()?.parse().ok());
        let total = res
            .headers()
            .get("Total-Results")
            .and_then(|s| s.to_str().ok()?.parse().ok());
        Ok(Page {
            version,
            total,
            items: res.json()?,
        })
    })
}
pub fn collections(id: &str, cancel: &AtomicBool) -> Result<Vec<Collection>> {
    let mut out = vec![Collection {
        key: String::new(),
        name: "My Library".into(),
        count: 0,
    }];
    for c in fetch(
        &format!("/users/{}/collections?format=json", enc(id)),
        cancel,
    )?
    .1
    {
        if let (Some(key), Some(name)) = (c["key"].as_str(), c["data"]["name"].as_str()) {
            out.push(Collection {
                key: key.to_string(),
                name: name.to_string(),
                count: c["meta"]["numItems"].as_u64().unwrap_or(0) as usize,
            });
        }
    }
    Ok(out)
}
pub fn file_name(name: &str) -> String {
    let cleaned = name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_') || c.is_whitespace())
        .collect::<String>();
    let name = cleaned
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("-");
    format!("{}.bib", if name.is_empty() { "zotero" } else { &name })
}
pub fn download(id: &str, c: &Collection, cancel: &AtomicBool) -> Result<Synced> {
    let path = if c.key.is_empty() {
        String::new()
    } else {
        format!("/collections/{}", enc(&c.key))
    };
    let (version, items) = fetch(
        &format!(
            "/users/{}{path}/items/top?format=json&include=bibtex",
            enc(id)
        ),
        cancel,
    )?;
    let mut entries = BTreeMap::new();
    for i in items {
        if let (Some(k), Some(b)) = (i["key"].as_str(), i["bibtex"].as_str())
            && !b.trim().is_empty()
        {
            entries.insert(k.to_string(), b.trim().to_string());
        }
    }
    Ok(Synced {
        name: c.name.clone(),
        file: file_name(&c.name),
        version,
        entries,
    })
}
pub(crate) fn citekey(bib: &str) -> Option<&str> {
    let (kind, body) = bib.trim_start().strip_prefix('@')?.split_once(['{', '('])?;
    if matches!(
        kind.trim().to_ascii_lowercase().as_str(),
        "string" | "comment" | "preamble"
    ) {
        return None;
    }
    let key = body.split_once(',')?.0.trim();
    (!key.is_empty() && !key.contains(['{', '}', '\n'])).then_some(key)
}

/// Locate an entire entry without consuming a following comment or a manual
/// reference. Braces inside quoted and nested field values are common in TeX.
pub(crate) fn entry_end(bib: &str) -> Option<usize> {
    let start = bib.find(['{', '('])?;
    let parens = bib.as_bytes()[start] == b'(';
    let mut braces = 0usize;
    let mut quoted = false;
    let mut escaped = false;
    for (i, c) in bib.char_indices().skip_while(|(n, _)| *n <= start) {
        if escaped {
            escaped = false;
            continue;
        }
        match c {
            '\\' => escaped = true,
            '"' if braces == 0 => quoted = !quoted,
            '{' => braces += 1,
            '}' if braces > 0 => braces -= 1,
            '}' if !parens && !quoted => return Some(i + 1),
            ')' if parens && !quoted && braces == 0 => return Some(i + 1),
            _ => {}
        }
    }
    None
}

fn keyed(data: &Synced) -> Result<BTreeMap<&str, (&str, &str)>> {
    let mut index = BTreeMap::new();
    for (id, entry) in &data.entries {
        let key = citekey(entry).context("Missing BibTeX key in Zotero response")?;
        ensure!(
            index.insert(key, (id.as_str(), entry.trim())).is_none(),
            "Duplicate citation key {key} in Zotero. Give each reference a unique key before syncing."
        );
    }
    Ok(index)
}

pub fn merge(original: &str, old: Option<&Synced>, new: &Synced) -> Result<String> {
    let crlf = original.contains("\r\n");
    let original = original.replace("\r\n", "\n");
    let previous = old.map(keyed).transpose()?.unwrap_or_default();
    let incoming = keyed(new)?;
    let mut keep_local = std::collections::HashSet::new();
    let mut seen = std::collections::HashSet::new();
    let mut manual = String::new();
    let mut rest = original.as_str();
    while !rest.is_empty() {
        let item = rest.trim_start_matches([' ', '\t']);
        if item.starts_with('@')
            && let Some(n) = entry_end(item)
        {
            let text = &item[..n];
            if let Some(key) = citekey(text)
                && (previous.contains_key(key) || incoming.contains_key(key))
            {
                ensure!(
                    seen.insert(key),
                    "Duplicate citation key {key} in the local bibliography."
                );
                let before = previous.get(key).copied();
                let after = incoming.get(key).copied();
                if before.is_some_and(|(_, value)| value == text)
                    || after.is_some_and(|(_, value)| value == text)
                {
                    rest = item[n..].strip_prefix('\n').unwrap_or(&item[n..]);
                    continue;
                }
                // Leave a local annotation intact when the remote item did not change.
                ensure!(
                    before.is_some() && before == after,
                    "Citation {key} has conflicting edits. Resolve it in {} before syncing.",
                    new.file
                );
                keep_local.insert(key);
            }
            let end = rest.len() - item.len() + n;
            manual.push_str(&rest[..end]);
            rest = &rest[end..];
        } else {
            let n = rest.find('\n').map_or(rest.len(), |i| i + 1);
            manual.push_str(&rest[..n]);
            rest = &rest[n..];
        }
    }
    let groups = std::iter::once(manual.trim_end()).chain(
        new.entries
            .values()
            .filter(|e| !citekey(e).is_some_and(|k| keep_local.contains(k)))
            .map(|s| s.trim()),
    );
    let mut text = groups
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n");
    if !text.is_empty() {
        text.push('\n');
    }
    Ok(if crlf {
        text.replace('\n', "\r\n")
    } else {
        text
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cancelled_connection_and_local_disconnect() -> Result<()> {
        let connection = || Connection {
            user: ("42".into(), "Fixture".into()),
            key: Zeroizing::new("zotero-test-only".to_owned()),
        };
        let mut settings = Settings::default();
        drop(connection());
        assert!(auth::secret(KEY)?.is_none());
        assert!(
            fetch("unused", &true.into())
                .unwrap_err()
                .to_string()
                .contains("Cancelled")
        );
        auth::simulate_keychain_denial(true);
        connection().save(&mut settings)?;
        assert!(settings.zotero_session_only);
        let mut persisted = settings.clone();
        expire_session(&mut persisted);
        assert!(persisted.zotero_user.is_some());
        assert!(disconnect(&mut settings).is_err());
        auth::simulate_keychain_denial(false);
        assert!(settings.zotero_user.is_none() && !settings.zotero_session_only);
        assert!(auth::secret(KEY)?.is_none());
        expire_session(&mut persisted);
        assert!(persisted.zotero_user.is_none());
        connection().save(&mut settings)?;
        assert!(!settings.zotero_session_only);
        assert_eq!(auth::secret(KEY)?.as_deref(), Some("zotero-test-only"));
        disconnect(&mut settings)?;
        assert!(auth::secret(KEY)?.is_none());
        Ok(())
    }
    #[test]
    fn complete_pages_or_no_write() -> Result<()> {
        let page = |offset: usize| Page {
            version: Some(4),
            total: Some(3),
            items: vec![serde_json::json!({"item":offset})],
        };
        let (version, items) = pages(|offset| Ok(page(offset)))?;
        assert_eq!(version, 4);
        assert_eq!(items.len(), 3);
        assert_eq!(items[2]["item"], 2);
        assert!(
            pages(|offset| Ok(Page {
                version: Some(4 + offset as u64),
                ..page(offset)
            }))
            .is_err()
        );
        assert!(
            pages(|offset| Ok(Page {
                items: vec![],
                ..page(offset)
            }))
            .is_err()
        );
        Ok(())
    }
    #[test]
    fn local_edits_and_comments_survive_sync() -> Result<()> {
        let entry = |title: &str| format!("@article{{ref,\n title = {{{title} {{A}}}}\n}}");
        let record = |title: &str| Synced {
            entries: [("item".into(), entry(title))].into_iter().collect(),
            file: "papers.bib".into(),
            ..Default::default()
        };
        let (before, after) = (record("One"), record("Two"));
        let decorate = |s: &str| {
            format!(
                "{}\r\n% My reminder\r\n@book(local, title=\"User text\")\r\n",
                entry(s).replace('\n', "\r\n")
            )
        };
        let local = decorate("Annotated");
        assert_eq!(merge(&local, Some(&before), &before)?, local);
        assert!(merge(&local, Some(&before), &after).is_err());
        assert!(merge(&local, None, &after).is_err());
        let updated = merge(&decorate("One"), Some(&before), &after)?;
        assert!(updated.contains("% My reminder\r\n@book(local, title=\"User text\")"));
        assert!(updated.ends_with(&format!("{}\r\n", entry("Two").replace('\n', "\r\n"))));
        assert_eq!(merge(&updated, Some(&after), &after)?, updated);
        Ok(())
    }
    #[test]
    fn sync_changed_and_deleted_entries() {
        let old = Synced {
            entries: [
                ("A".into(), "@book{old, x}".into()),
                ("B".into(), "@book{gone, y}".into()),
            ]
            .into_iter()
            .collect(),
            ..Default::default()
        };
        let new = Synced {
            entries: [("A".into(), "@book{new, z}".into())].into_iter().collect(),
            ..Default::default()
        };
        let result = merge(
            "@book{old, x}\n@book{mine, q}\n@book{gone, y}",
            Some(&old),
            &new,
        )
        .unwrap();
        assert_eq!(result, "@book{mine, q}\n\n@book{new, z}\n");
        assert_eq!(file_name("My Library"), "my-library.bib");
    }
}
