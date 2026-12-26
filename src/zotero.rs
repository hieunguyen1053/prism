//! Zotero connection and read-only Web API. Credentials never travel in project settings.
mod api;
mod state;
pub use api::{Client, Library, Paper};
pub use state::{Cache, Link, Links, Options, Scope};

use crate::{auth, net, storage::Settings};
use anyhow::{Context, Result, ensure};
use base64::Engine;
use hmac::{Hmac, Mac};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use serde_json::Value;
use sha1::Sha1;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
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
    let res: Value = Client::with_key("", key.to_string())?.json("/keys/current")?;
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
}
