//! Access to API keys and Sign in with ChatGPT. Only the selected provider
//! supplies credentials. A failed plan request is never retried using an API key.
use crate::{
    net,
    storage::{Provider, Settings, Store},
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::sync::{Arc, atomic::AtomicBool};
use std::time::Duration;

pub const OPENAI: &str = "https://api.openai.com/v1";
pub const USAGE: &str = "https://chatgpt.com/settings/usage";
const AUTH: &str = "https://auth.openai.com/api/accounts/authorize";
const TOKEN: &str = "https://auth.openai.com/api/accounts/oauth/token";
const REVOKE: &str = "https://auth.openai.com/api/accounts/oauth/revoke";
const ISSUER: &str = "https://auth.openai.com";
const JWKS: &str = "https://auth.openai.com/.well-known/jwks.json";
const DYNAMIC: &str = "dynamic_agent_client";
const SCOPES: &str =
    "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct";
const SERVICE: &str = "com.logitropic.prism";

mod credentials;
pub use credentials::{secret, set_secret, store_new, temporary};
#[cfg(test)]
pub(crate) fn simulate_keychain_denial(denied: bool) {
    credentials::DENIED.set(denied);
}
#[derive(Debug)]
struct Reconnect;
impl std::fmt::Display for Reconnect {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Continue with ChatGPT in Settings → Integrations to reconnect.")
    }
}
impl std::error::Error for Reconnect {}
#[derive(Debug)]
struct EnablePlan;
impl std::fmt::Display for EnablePlan {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ChatGPT plan usage is disabled. Enable it in Integrations or choose a separate API account.")
    }
}
impl std::error::Error for EnablePlan {}
pub fn needs_reconnect(e: &anyhow::Error) -> bool {
    e.is::<credentials::Unavailable>() || e.is::<Reconnect>()
}
pub fn needs_consent(e: &anyhow::Error) -> bool {
    e.is::<EnablePlan>()
}
pub fn check_api_session(settings: &Settings, base: &str) -> Result<()> {
    ensure!(
        !settings.api_session_only || base != settings.base_url || temporary_api(base),
        "The last API key was available for one session only. Enter it again in Settings → Integrations."
    );
    Ok(())
}
pub fn temporary_plan(id: &str) -> bool {
    keychain_slot(id).is_ok_and(|slot| credentials::temporary(&slot))
}
pub fn temporary_api(base: &str) -> bool {
    credentials::temporary(&key_id(base))
}
pub fn open_browser(url: &str) -> Result<()> {
    let parsed = url::Url::parse(url).context("Invalid authorization URL")?;
    ensure!(
        parsed.scheme() == "https",
        "Authorization URL must use HTTPS"
    );
    #[cfg(target_os = "macos")]
    {
        use objc2_foundation::{NSString, NSURL};
        let url = NSURL::URLWithString(&NSString::from_str(parsed.as_str()))
            .context("Invalid authorization URL")?;
        ensure!(
            objc2_app_kit::NSWorkspace::sharedWorkspace().openURL(&url),
            "Cannot open system browser"
        );
        Ok(())
    }
    #[cfg(target_os = "linux")]
    {
        std::process::Command::new("xdg-open")
            .arg(parsed.as_str())
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .context("Cannot open system browser (xdg-open is unavailable)")?;
        Ok(())
    }
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("rundll32.exe")
            .args(["url.dll,FileProtocolHandler", parsed.as_str()])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .context("Cannot open system browser")?;
        Ok(())
    }
}
fn key_id(base: &str) -> String {
    format!("api-key-{base}")
}
pub fn save_api(old: &str, new: &str, key: &str) -> Result<String> {
    let base = net::canonical_base(new)?;
    if !key.trim().is_empty() {
        store_new(&key_id(&base), key.trim())?;
    }
    if old != base {
        // Losing access to the prior endpoint must not block a new connection.
        let _ = set_secret(&key_id(old), None);
    }
    Ok(base)
}
pub fn forget_api(base: &str) -> Result<()> {
    set_secret(&key_id(base), None)
}
fn api_key(base: &str) -> Result<String> {
    if let Some(key) = secret(&key_id(base))? {
        return Ok(key);
    }
    if base == OPENAI {
        return std::env::var("OPENAI_API_KEY")
            .ok()
            .filter(|s| !s.is_empty())
            .context("Enter your API key in Settings → Integrations");
    }
    // Local or self-hosted servers can be configured without authentication.
    Ok(String::new())
}
pub fn connection(settings: &Settings) -> Result<(String, String)> {
    match settings.provider {
        Provider::Compatible => {
            let base = net::canonical_base(&settings.base_url)?;
            check_api_session(settings, &base)?;
            let key = api_key(&base)?;
            Ok((base, key))
        }
        Provider::ChatGPT => {
            let registration = settings
                .chatgpt_account
                .as_deref()
                .context("Continue with ChatGPT in Settings → Integrations")?;
            if settings.chatgpt_session_only && !temporary_plan(registration) {
                return Err(Reconnect.into());
            }
            if settings.plan_disabled {
                return Err(EnablePlan.into());
            }
            ensure!(
                settings
                    .plan_models
                    .iter()
                    .any(|(slug, _)| slug == settings.current_model()),
                "Select an available ChatGPT model."
            );
            Ok((OPENAI.to_owned(), access_token(registration)?))
        }
    }
}
pub fn parse_models(data: &Value, plan: bool) -> Result<Vec<(String, String)>> {
    let list = data[if plan { "models" } else { "data" }]
        .as_array()
        .or_else(|| if plan { None } else { data.as_array() })
        .context("The endpoint did not return a model list")?;
    let mut result = Vec::new();
    for item in list {
        let id = if plan {
            if item["visibility"] != "list" {
                continue;
            }
            item["slug"].as_str()
        } else {
            item["id"].as_str().or(item.as_str())
        };
        if let Some(id) = id
            && !id.is_empty()
            && !result.iter().any(|(s, _)| s == id)
        {
            result.push((
                id.to_string(),
                item["display_name"].as_str().unwrap_or(id).to_owned(),
            ));
        }
    }
    ensure!(
        !result.is_empty(),
        "No available models were returned by this account"
    );
    Ok(result)
}
pub fn models(base: &str, key: &str, registration: Option<&str>) -> Result<Vec<(String, String)>> {
    let plan = registration.is_some();
    let base = net::canonical_base(base)?;
    if plan {
        ensure!(
            base == OPENAI,
            "ChatGPT requires the official OpenAI endpoint"
        );
    }
    let key = if let Some(id) = registration {
        access_token(id)?
    } else if key.is_empty() {
        api_key(&base)?
    } else {
        key.to_owned()
    };
    let mut request = net::client()?.get(format!("{base}/models"));
    if !key.is_empty() {
        request = request.bearer_auth(key);
    }
    let r = request.send()?;
    ensure!(
        r.status().is_success(),
        "Model list request returned HTTP {}",
        r.status()
    );
    parse_models(&r.json()?, plan)
}

#[derive(Serialize, Deserialize)]
struct Session {
    host_id: String,
    client_id: String,
    subject: String,
    email: String,
    id_token: String,
    access_token: String,
    refresh_token: String,
    expires_at: i64,
    scope: String,
}
#[derive(Deserialize)]
struct Grant {
    access_token: String,
    refresh_token: Option<String>,
    id_token: Option<String>,
    token_type: String,
    expires_in: i64,
    scope: Option<String>,
}
#[derive(Deserialize, Clone)]
struct Claims {
    sub: String,
    email: Option<String>,
    nonce: Option<String>,
}
fn validate(token: &str, client: &str, nonce: Option<&str>) -> Result<Claims> {
    validate_with_keys(token, client, nonce, || {
        Ok(net::client()?
            .get(JWKS)
            .send()?
            .error_for_status()?
            .json()?)
    })
}

fn validate_with_keys(
    token: &str,
    client: &str,
    nonce: Option<&str>,
    load_keys: impl FnOnce() -> Result<jsonwebtoken::jwk::JwkSet>,
) -> Result<Claims> {
    use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode, decode_header};
    let header = decode_header(token)?;
    ensure!(header.alg == Algorithm::RS256, "Unsupported ID token");
    let kid = header.kid.as_deref().context("Missing key identifier")?;
    let keys = load_keys()?;
    let key = keys.find(kid).context("Unknown OpenAI public key")?;
    let mut validation = Validation::new(Algorithm::RS256);
    validation.set_audience(&[client]);
    validation.set_issuer(&[ISSUER]);
    validation.set_required_spec_claims(&["exp", "iss", "sub", "aud"]);
    validation.leeway = 15;
    let claims = decode::<Claims>(token, &DecodingKey::from_jwk(key)?, &validation)?.claims;
    ensure!(!claims.sub.is_empty(), "Missing account identity");
    if let Some(nonce) = nonce {
        ensure!(
            claims.nonce.as_deref() == Some(nonce),
            "Invalid authorization nonce"
        );
    }
    Ok(claims)
}
fn permitted(scope: &str) -> bool {
    scope
        .split_whitespace()
        .any(|s| s == "chatgpt.tokens.use.direct")
}
impl Session {
    fn id(&self) -> String {
        format!(
            "{:x}",
            Sha256::digest(format!(
                "{}\0{}\0{}",
                self.host_id, self.client_id, self.subject
            ))
        )
    }
    fn name(&self) -> String {
        let account = if self.email.is_empty() {
            "ChatGPT"
        } else {
            &self.email
        };
        format!("{account} · {}", &self.id()[..8])
    }
    fn clear(&mut self) {
        self.access_token.clear();
        self.refresh_token.clear();
        self.scope.clear();
        self.id_token.clear();
        self.expires_at = 0;
    }
}
const LEGACY: &str = "chatgpt-session";
pub fn is_registration(id: &str) -> bool {
    id.len() == 64 && id.bytes().all(|c| c.is_ascii_hexdigit())
}
fn keychain_slot(id: &str) -> Result<String> {
    ensure!(
        is_registration(id),
        "Your saved ChatGPT session needs to be reconnected."
    );
    Ok(format!("chatgpt-{id}"))
}
// A file lock works for separate Prism processes as well as concurrent windows.
// It contains no tokens. Holding it through a refresh prevents reuse of the old token.
fn lock(name: &str, wait: bool) -> Result<std::fs::File> {
    lock_at(&crate::storage::home(), name, wait)
}
fn lock_at(home: &std::path::Path, name: &str, wait: bool) -> Result<std::fs::File> {
    let path = home.join(format!("{name}.lock"));
    #[cfg(unix)]
    let file = {
        use std::os::unix::fs::OpenOptionsExt;
        std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(path)?
    };
    #[cfg(windows)]
    let file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?;
    if wait {
        file.lock()?
    } else {
        file.try_lock()
            .context("Another account operation is running")?
    }
    Ok(file)
}
fn session(id: &str) -> Result<Session> {
    let data = secret(&keychain_slot(id)?)?.ok_or(Reconnect)?;
    let s: Session = serde_json::from_str(&data).map_err(|_| Reconnect)?;
    if s.id() != id || s.client_id.is_empty() || s.client_id == DYNAMIC || s.subject.is_empty() {
        return Err(Reconnect.into());
    }
    Ok(s)
}
fn save(session: &Session) -> Result<()> {
    ensure!(
        !session.access_token.is_empty() && !session.id_token.is_empty(),
        "Incomplete ChatGPT session"
    );
    store_new(
        &keychain_slot(&session.id())?,
        &serde_json::to_string(session)?,
    )
}
fn legacy_label_matches(account: &str, session: &Session) -> bool {
    if session.email.is_empty() {
        account == "ChatGPT"
    } else {
        account.eq_ignore_ascii_case(&session.email)
    }
}

/// Builds with a single account used its display name as the active account
/// and a fixed system credential item. Do not treat that display name as a new ID.
pub fn upgrade_account(store: &Store, settings: &mut Settings) -> Result<()> {
    if settings.chatgpt_session_only
        && let Some(id) = settings.chatgpt_account.clone()
        && !temporary_plan(&id)
    {
        settings.registrations.retain(|(key, _)| key != &id);
        settings.disconnect_plan();
        store.set("preferences", settings)?;
        if settings.provider == Provider::ChatGPT {
            return Err(Reconnect.into());
        }
    }
    if settings.provider != Provider::ChatGPT {
        return Ok(());
    }
    let result = upgrade_legacy(store, settings);
    if result.as_ref().is_err_and(needs_reconnect)
        && settings
            .chatgpt_account
            .as_deref()
            .is_some_and(|id| !is_registration(id))
    {
        settings.disconnect_plan();
        store.set("preferences", settings)?;
        anyhow::bail!(
            "Continue with ChatGPT to authorize this build. Prism could not access the previous system credential."
        );
    }
    result
}
fn upgrade_legacy(store: &Store, settings: &mut Settings) -> Result<()> {
    let Some(label) = settings
        .chatgpt_account
        .clone()
        .filter(|id| !is_registration(id))
    else {
        return Ok(());
    };
    let _guard = lock_at(&store.home, "chatgpt-upgrade", true)?;
    let mut previous = settings.clone();
    previous.provider = Provider::ChatGPT;
    let old_scope = crate::conversation::scope(&previous);
    let alias = format!("conversation-migration:{old_scope}");
    let host = store.host_id()?;
    let old = secret(LEGACY)?;
    let legacy = old
        .as_deref()
        .and_then(|data| serde_json::from_str::<Session>(data).ok())
        .filter(|s| {
            s.host_id == host
                && legacy_label_matches(&label, s)
                && !s.subject.is_empty()
                && !s.client_id.is_empty()
                && s.client_id != DYNAMIC
        });
    let Some(legacy) = legacy else {
        // Do not delete an unrelated or unreadable credential. A fresh sign-in
        // remains possible when a prior installation's profile has been copied.
        settings.disconnect_plan();
        store.set("preferences", settings)?;
        anyhow::bail!(
            "The previous ChatGPT session is unavailable. Continue with ChatGPT to sign in again."
        );
    };
    let id = legacy.id();
    let slot = keychain_slot(&id)?;
    let _account_guard = lock_at(&store.home, &slot, true)?;
    // Prefer the new credential if an interruption left both copies on disk.
    let current = if secret(&slot)?.is_some() {
        session(&id)?
    } else {
        set_secret(&slot, old.as_deref())?;
        session(&id)?
    };
    let mut next = settings.clone();
    next.remember_registration(id, current.name());
    previous.chatgpt_account = next.chatgpt_account.clone();
    let new_scope = crate::conversation::scope(&previous);
    if !permitted(&current.scope) || current.access_token.is_empty() {
        next.disconnect_plan();
    }
    let transaction = store.db.unchecked_transaction()?;
    if store.get::<Option<String>>(&alias).is_none() {
        store.set(&alias, &new_scope)?;
    }
    store.set("preferences", &next)?;
    transaction.commit()?;
    *settings = next;
    // Retire only the original item after the replacement and settings are durable.
    if secret(LEGACY)? == old {
        set_secret(LEGACY, None)?;
    }
    Ok(())
}

// Only a terminal refresh error invalidates stored tokens. A failed network
// request or temporarily unavailable authentication service leaves them intact.
fn invalid_refresh(data: &Value) -> bool {
    let code = data["error"]
        .as_str()
        .or_else(|| data["error"]["code"].as_str())
        .or_else(|| data["code"].as_str());
    matches!(
        code,
        Some(
            "invalid_grant"
                | "invalid_refresh_token"
                | "token_expired"
                | "refresh_token_expired"
                | "refresh_token_invalidated"
                | "refresh_token_reused"
        )
    )
}
fn grant(fields: &[(&str, &str)]) -> Result<Grant> {
    let r = net::client()?.post(TOKEN).form(fields).send()?;
    if !r.status().is_success() {
        let status = r.status();
        if fields.contains(&("grant_type", "refresh_token"))
            && status.is_client_error()
            && r.json::<Value>().is_ok_and(|v| invalid_refresh(&v))
        {
            return Err(Reconnect.into());
        }
        anyhow::bail!("ChatGPT authorization failed ({status}). Try again.");
    }
    let data: Grant = r.json()?;
    ensure!(
        !data.access_token.is_empty()
            && data.token_type.eq_ignore_ascii_case("bearer")
            && data.expires_in > 0,
        "Incomplete ChatGPT authorization"
    );
    Ok(data)
}
fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

fn authorize_uri(
    uri: &str,
    host: &str,
    prev: Option<&Session>,
    state: &str,
    nonce: &str,
    verifier: &str,
) -> Result<url::Url> {
    let mut url = url::Url::parse(AUTH)?;
    {
        let mut p = url.query_pairs_mut();
        p.append_pair(
            "client_id",
            prev.map(|s| s.client_id.as_str()).unwrap_or(DYNAMIC),
        )
        .append_pair("ext_agent_host_id", host)
        .append_pair("redirect_uri", uri)
        .append_pair("response_type", "code")
        .append_pair("scope", SCOPES)
        .append_pair("resource", OPENAI)
        .append_pair("state", state)
        .append_pair("nonce", nonce)
        .append_pair("code_challenge_method", "S256")
        .append_pair(
            "code_challenge",
            &net::urlsafe(Sha256::digest(verifier.as_bytes())),
        );
        if let Some(prev) = prev {
            if !prev.access_token.is_empty() && !permitted(&prev.scope) {
                p.append_pair("prompt", "consent");
            }
            if !prev.id_token.is_empty() {
                p.append_pair("id_token_hint", &prev.id_token);
            }
            if !prev.email.is_empty() {
                p.append_pair("login_hint", &prev.email);
            }
        } else {
            p.append_pair("agent_name_hint", "Prism");
        }
    }
    Ok(url)
}
fn issued_client(known: Option<&str>, returned: Option<&str>) -> Result<String> {
    if let Some(known) = known
        && let Some(returned) = returned
    {
        ensure!(known == returned, "ChatGPT registration mismatch");
    }
    let client = known
        .or(returned)
        .context("Incomplete ChatGPT client registration")?;
    ensure!(
        client != DYNAMIC && !client.is_empty(),
        "Missing issued client ID"
    );
    Ok(client.to_owned())
}
pub fn login(host: &str, id: Option<&str>, cancel: Arc<AtomicBool>) -> Result<(String, String)> {
    let slot = id
        .map(keychain_slot)
        .transpose()?
        .unwrap_or_else(|| "chatgpt-register".into());
    let _guard = lock(&slot, false)?;
    let saved = id.map(session).transpose()?;
    let prev = saved.as_ref();
    if let Some(s) = prev {
        ensure!(
            s.host_id == host,
            "Choose a ChatGPT registration from this installation."
        );
    }
    let callback = net::Callback::bind("/auth/callback")?;
    let uri = callback.uri.clone();
    let state = net::random();
    let nonce = net::random();
    let verifier = net::random();
    let url = authorize_uri(&uri, host, prev, &state, &nonce, &verifier)?;
    open_browser(url.as_str())?;
    let result = callback.wait("state", &state, cancel.clone())?;
    let client = issued_client(
        prev.map(|s| s.client_id.as_str()),
        result.get("client_id").map(String::as_str),
    )?;
    let code = result
        .get("code")
        .context("ChatGPT omitted the authorization code")?;
    let grant = grant(&[
        ("grant_type", "authorization_code"),
        ("client_id", &client),
        ("code", code),
        ("code_verifier", &verifier),
        ("redirect_uri", &uri),
        ("resource", OPENAI),
    ])?;
    let id_token = grant.id_token.context("Missing identity token")?;
    let claims = validate(&id_token, &client, Some(&nonce))?;
    if let Some(previous) = prev {
        ensure!(
            previous.subject == claims.sub,
            "Wrong ChatGPT account. Sign in to the original account."
        );
    }
    let session = Session {
        host_id: host.into(),
        client_id: client,
        subject: claims.sub,
        email: claims.email.unwrap_or_default(),
        id_token,
        access_token: grant.access_token,
        refresh_token: grant.refresh_token.unwrap_or_default(),
        scope: grant.scope.unwrap_or_default(),
        expires_at: now().saturating_add(grant.expires_in),
    };
    if let Some(id) = id {
        ensure!(session.id() == id, "ChatGPT registration changed");
    }
    let _new_guard = if id.is_none() {
        Some(lock(&keychain_slot(&session.id())?, false)?)
    } else {
        None
    };
    if cancel.load(std::sync::atomic::Ordering::Acquire) {
        revoke(&session);
        anyhow::bail!("Cancelled")
    }
    save(&session)?;
    Ok((session.id(), session.name()))
}
fn access_token(registration: &str) -> Result<String> {
    let _guard = lock(&keychain_slot(registration)?, false)?;
    let mut s = session(registration)?;
    if s.access_token.is_empty() {
        return Err(Reconnect.into());
    }
    if !permitted(&s.scope) {
        return Err(EnablePlan.into());
    }
    if s.expires_at > now() + 90 {
        return Ok(s.access_token);
    }
    let refreshed = if s.refresh_token.is_empty() {
        Err(Reconnect.into())
    } else {
        grant(&[
            ("grant_type", "refresh_token"),
            ("refresh_token", &s.refresh_token),
            ("client_id", &s.client_id),
            ("resource", OPENAI),
        ])
    };
    let new = match refreshed {
        Err(e) if e.is::<Reconnect>() => {
            clear_tokens(&mut s)?;
            return Err(e);
        }
        result => result?,
    };
    if let Some(id_token) = new.id_token {
        let claims = validate(&id_token, &s.client_id, None)?;
        ensure!(claims.sub == s.subject, "Account identity changed");
        s.id_token = id_token;
    }
    s.access_token = new.access_token;
    s.refresh_token = new
        .refresh_token
        .context("Missing replacement refresh token. Sign in again.")?;
    s.expires_at = now().saturating_add(new.expires_in);
    if let Some(scope) = new.scope {
        s.scope = scope
    }
    save(&s)?;
    if !permitted(&s.scope) {
        return Err(EnablePlan.into());
    }
    Ok(s.access_token)
}
fn clear_tokens(s: &mut Session) -> Result<bool> {
    let slot = keychain_slot(&s.id())?;
    s.clear();
    if let Err(error) = set_secret(&slot, Some(&serde_json::to_string(s)?)) {
        set_secret(&slot, None).context(error)?;
        return Ok(false);
    }
    Ok(true)
}
pub struct SignedOut {
    pub confirmed: bool,
    pub remembered: bool,
}
fn revoke(s: &Session) -> bool {
    if s.refresh_token.is_empty() {
        return s.access_token.is_empty();
    }
    let Ok(client) = net::client() else {
        return false;
    };
    for delay in [0, 300, 900] {
        if delay > 0 {
            std::thread::sleep(Duration::from_millis(delay));
        }
        let result = client
            .post(REVOKE)
            .timeout(Duration::from_secs(6))
            .form(&[
                ("token", s.refresh_token.as_str()),
                ("token_type_hint", "refresh_token"),
                ("client_id", &s.client_id),
            ])
            .send();
        if let Ok(r) = result {
            if r.status() == 200 {
                return true;
            }
            if !r.status().is_server_error() {
                break;
            }
        }
    }
    false
}
pub fn logout(registration: &str) -> Result<SignedOut> {
    logout_at(&crate::storage::home(), registration)
}
fn logout_at(home: &std::path::Path, registration: &str) -> Result<SignedOut> {
    let legacy = !is_registration(registration);
    let slot = if legacy {
        LEGACY.to_string()
    } else {
        keychain_slot(registration)?
    };
    let _guard = lock_at(home, &slot, true)?;
    let inaccessible = SignedOut {
        confirmed: false,
        remembered: false,
    };
    let Some(bytes) = secret(&slot)? else {
        return Ok(inaccessible);
    };
    let Ok(mut s) = serde_json::from_str::<Session>(&bytes) else {
        if !legacy {
            set_secret(&slot, None)?;
        }
        return Ok(inaccessible);
    };
    if (legacy && !legacy_label_matches(registration, &s)) || (!legacy && s.id() != registration) {
        return Ok(inaccessible);
    }
    let confirmed = revoke(&s);
    let remembered = if legacy {
        set_secret(&slot, None)?;
        false
    } else {
        clear_tokens(&mut s)?
    };
    Ok(SignedOut {
        confirmed,
        remembered,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verify_id_token_with_local_public_keys() -> Result<()> {
        use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
        // Signed once with a disposable test key. Only the public components
        // and signature are needed to exercise ID token verification offline.
        let modulus = concat!(
            "0am3tq0rh4kAQPYO15_ZGD6p0mpyJL5S0_f_LOOy-p293QEy5PPGIXshb5Igvanjp9WsfoNd2F",
            "lyXNM5vWIEs31YM4qGo4q4XHu0YPa4xFzH__Soy6m172m4_J4xN_pNoSMp7FjFSGcASAMg5VOy",
            "p69DnHMduAMXaxtTdc_YSG9mFMOziQHKrt7P5QbUY-ytS0fsrN1qBzDFlHwtgPKRpj9mfun4ye",
            "wc7A2aJ0xMew9Q8BnxMvx9_mElUQ0aYdjoljbdx8WKTDE7TEQb2SBLVy9cnS9Sffr4x1Il7lT_",
            "Ab6W4QYQg0iiS7uQET7hGxWRv9WFzZ0PGtBSoIGX0XuxKQ",
        );
        let signature = concat!(
            "uvIQTdS-CxbBurr7QjNf_300cK76Et_eOd4-AHwfGRu_83RQE1DPkRqtnHpcsyHos_fRmYwb3-",
            "0eSPL_WIUGKWKCftmSzIMY0wEqcHmN9GFJLjkN7ivzUA8UmN51D5_d7BreLGD9hWMgfGcaMfAU",
            "IgH2cOcvHuX8s30-iBWo8BAc8vKZS9MoohhnK_WSQ1I9nq2QhBF6v_gTZCKe0gi0kMlFTNXpcg",
            "DnAApANkyvlCeiLWV8dzwjmh-tVwmg-UGcAQugtiqlXWpcSXp734Q6V1-0NAosz8KSX-mnBOu_",
            "87je55voFDYFOvkCI9v6gwYDdM57Q4kVB02b09_HmZGJ2Q",
        );
        let header = r#"{"alg":"RS256","kid":"fixture"}"#;
        let payload = r#"{"iss":"https://auth.openai.com","aud":"prism-test","sub":"fixture-user","nonce":"test-nonce","exp":4102444800}"#;
        let fixture = |claims: &str| {
            format!(
                "{}.{}.{signature}",
                URL_SAFE_NO_PAD.encode(header),
                URL_SAFE_NO_PAD.encode(claims),
            )
        };
        let keys = || {
            Ok(serde_json::from_value(serde_json::json!({
                "keys": [{
                    "kty": "RSA", "kid": "fixture", "alg": "RS256",
                    "use": "sig", "n": modulus, "e": "AQAB"
                }]
            }))?)
        };
        let token = fixture(payload);
        let claims = validate_with_keys(&token, "prism-test", Some("test-nonce"), keys)?;
        assert_eq!(claims.sub, "fixture-user");
        assert!(validate_with_keys(&token, "other-client", None, keys).is_err());
        assert!(validate_with_keys(&token, "prism-test", Some("other-nonce"), keys).is_err());
        let missing_key = || Ok(jsonwebtoken::jwk::JwkSet::default());
        assert!(validate_with_keys(&token, "prism-test", None, missing_key).is_err());
        let altered = fixture(&payload.replace("fixture-user", "different-user"));
        assert!(validate_with_keys(&altered, "prism-test", None, keys).is_err());
        Ok(())
    }

    fn authorization_query(host: &str, previous: Option<&Session>) -> Result<net::Params> {
        let state = net::random();
        let nonce = net::random();
        let verifier = net::random();
        let url = authorize_uri(
            "http://127.0.0.1:12345/auth/callback",
            host,
            previous,
            &state,
            &nonce,
            &verifier,
        )?;
        assert!(!url.as_str().contains(&verifier));
        let q = url.query_pairs().into_owned().collect::<net::Params>();
        assert_eq!(q["state"], state);
        assert_eq!(q["nonce"], nonce);
        assert_eq!(q["code_challenge_method"], "S256");
        assert_eq!(q["code_challenge"], net::urlsafe(Sha256::digest(&verifier)));
        Ok(q)
    }

    #[test]
    fn openai_registration_and_scopes() -> Result<()> {
        let q = authorization_query("urn:uuid:id", None)?;
        assert_eq!(q["client_id"], DYNAMIC);
        assert_eq!(q["resource"], OPENAI);
        assert_eq!(q["agent_name_hint"], "Prism");
        assert!(permitted(&q["scope"]));
        assert!(!permitted("openid profile email"));
        assert!(issued_client(None, None).is_err());
        assert!(issued_client(None, Some(DYNAMIC)).is_err());
        assert!(issued_client(Some("old"), Some("other")).is_err());
        assert_eq!(issued_client(Some("old"), None)?, "old");
        Ok(())
    }
    #[test]
    fn separate_credentials_even_if_email_and_subject_match() -> Result<()> {
        let account = |client: &str| Session {
            host_id: "test-device".into(),
            client_id: client.into(),
            email: "example@test.invalid".into(),
            subject: "account".into(),
            access_token: format!("fixture-{client}"),
            refresh_token: "one-time".into(),
            id_token: "hint".into(),
            scope: SCOPES.into(),
            expires_at: now() + 90,
        };
        let mut a = account("one");
        let b = account("two");
        assert_ne!(a.name(), b.name());
        assert_ne!(a.id(), b.id());
        save(&a)?;
        save(&b)?;
        let mut config = Settings {
            provider: Provider::ChatGPT,
            chatgpt_account: Some(a.id()),
            ..Default::default()
        };
        let history = crate::conversation::scope(&config);
        config.chatgpt_account = Some(b.id());
        assert_ne!(history, crate::conversation::scope(&config));
        let query = authorization_query(&a.host_id, Some(&a))?;
        assert_eq!(query["client_id"], "one");
        assert_eq!(query["id_token_hint"], "hint");
        assert!(!query.contains_key("agent_name_hint"));
        let label = a.name();
        a.clear();
        assert_eq!(a.name(), label);
        assert!(
            a.refresh_token.is_empty()
                && a.access_token.is_empty()
                && a.id_token.is_empty()
                && a.scope.is_empty()
        );
        assert!(save(&a).is_err());
        set_secret(&keychain_slot(&a.id())?, Some(&serde_json::to_string(&a)?))?;
        assert_eq!(session(&b.id())?.access_token, "fixture-two");
        let other = serde_json::to_string(&b)?;
        set_secret(&keychain_slot(&a.id())?, Some(&other))?;
        assert!(session(&a.id()).is_err());
        Ok(())
    }
    #[test]
    fn api_keys_are_scoped_by_endpoint() -> Result<()> {
        let host = "https://inference.test.invalid/v1";
        let next = "https://another.test.invalid/v1";
        assert_eq!(save_api(host, host, "api-fixture")?, host);
        assert_eq!(api_key(host)?, "api-fixture");
        assert!(api_key(next)?.is_empty());
        assert!(save_api(host, "http://untrusted.invalid", "api-fixture").is_err());
        assert_eq!(api_key(host)?, "api-fixture");
        save_api(host, next, "")?;
        assert!(api_key(host)?.is_empty());
        assert!(api_key(next)?.is_empty());
        Ok(())
    }
    #[test]
    fn legacy_account_upgrade_and_sign_out_recovery() -> Result<()> {
        use crate::conversation::{Conversation, scope};
        let dir = tempfile::tempdir()?;
        let store = Store::at(dir.path().to_owned())?;
        let old = Session {
            host_id: store.host_id()?,
            client_id: "existing-registration".into(),
            subject: "legacy-profile".into(),
            email: "legacy@example.invalid".into(),
            id_token: "fixture".into(),
            access_token: "fixture".into(),
            refresh_token: String::new(),
            expires_at: now() + 900,
            scope: SCOPES.into(),
        };
        let mut settings = Settings {
            provider: Provider::ChatGPT,
            chatgpt_account: Some(old.email.clone()),
            chatgpt_model: "example".into(),
            plan_models: vec![("example".into(), "Example".into())],
            ..Default::default()
        };
        let previous = settings.clone();
        set_secret(LEGACY, Some(&serde_json::to_string(&old)?))?;
        let chat = Conversation::begin("Legacy conversation", &settings);
        chat.save(&store.home, &store)?;
        upgrade_account(&store, &mut settings)?;
        let id = old.id();
        assert_eq!(settings.chatgpt_account.as_ref(), Some(&id));
        assert!(secret(LEGACY)?.is_none());
        assert!(
            settings
                .registration_label()
                .unwrap()
                .starts_with("legacy@")
        );
        assert_eq!(session(&id)?.access_token, old.access_token);
        assert_eq!(
            Conversation::load(&chat.id, &store.home, &store)?.scope,
            scope(&settings)
        );
        assert_eq!(
            store
                .get::<Settings>("preferences")
                .chatgpt_account
                .as_ref(),
            Some(&id)
        );
        upgrade_account(&store, &mut settings)?;
        assert_eq!(settings.registrations.len(), 1);
        settings.disconnect_plan();
        assert!(
            settings.chatgpt_account.is_none()
                && settings.chatgpt_model.is_empty()
                && settings.plan_models.is_empty()
        );
        assert_eq!(settings.provider, Provider::ChatGPT);
        let signed_out = logout_at(&store.home, &id)?;
        assert!(signed_out.remembered && !signed_out.confirmed);
        let after = session(&id)?;
        assert_eq!(after.client_id, old.client_id);
        assert!(
            after.access_token.is_empty()
                && after.refresh_token.is_empty()
                && after.id_token.is_empty()
        );
        assert!(logout_at(&store.home, &id)?.confirmed);
        let mut missing = previous;
        assert!(upgrade_account(&store, &mut missing).is_err());
        assert!(missing.chatgpt_account.is_none());
        assert!(!logout_at(&store.home, &old.email)?.remembered);
        for key in ["not an id".to_owned(), "1".repeat(64)] {
            assert!(!logout_at(&store.home, &key)?.remembered);
        }
        set_secret(&keychain_slot(&id)?, Some("corrupt"))?;
        assert!(!logout_at(&store.home, &id)?.remembered);
        assert!(secret(&keychain_slot(&id)?)?.is_none());
        Ok(())
    }
    #[test]
    fn denied_keychain_can_reconnect_without_using_any_stored_credential() -> Result<()> {
        struct Reset;
        impl Drop for Reset {
            fn drop(&mut self) {
                credentials::DENIED.set(false);
            }
        }
        let _reset = Reset;
        let dir = tempfile::tempdir()?;
        let store = Store::at(dir.path().to_owned())?;
        let host = store.host_id()?;
        let mut config = Settings {
            chatgpt_account: Some("legacy@blocked.test".into()),
            provider: Provider::Compatible,
            ..Settings::default()
        };
        credentials::DENIED.set(true);
        // API mode must not try to unlock or access the prior ChatGPT item.
        upgrade_account(&store, &mut config)?;
        assert!(config.chatgpt_account.is_some());
        config.provider = Provider::ChatGPT;
        let error = upgrade_account(&store, &mut config).unwrap_err();
        assert!(error.to_string().contains("Continue with ChatGPT"));
        assert!(config.chatgpt_account.is_none() && config.provider == Provider::ChatGPT);
        assert!(
            store
                .get::<Settings>("preferences")
                .chatgpt_account
                .is_none()
        );
        let base = "https://blocked.test.invalid/v1";
        assert!(needs_reconnect(&api_key(base).unwrap_err()));
        save_api(OPENAI, base, "temporary-key-fixture")?;
        assert!(temporary_api(base));
        assert_eq!(api_key(base)?, "temporary-key-fixture");
        let session_data = Session {
            host_id: host,
            client_id: "new-connection".into(),
            subject: "account".into(),
            email: "email@test.invalid".into(),
            id_token: "new".into(),
            access_token: "new-access".into(),
            refresh_token: String::new(),
            expires_at: now() + 500,
            scope: SCOPES.into(),
        };
        let id = session_data.id();
        save(&session_data)?;
        assert!(temporary_plan(&id));
        assert_eq!(session(&id)?.access_token, "new-access");
        assert!(
            !String::from_utf8_lossy(&std::fs::read(dir.path().join("prism.sqlite3"))?)
                .contains("temporary-key-fixture")
        );
        let _ = forget_api(base);
        let _ = logout_at(&store.home, &id);
        assert!(!temporary_api(base) && !temporary_plan(&id));
        credentials::DENIED.set(false);
        assert!(secret(&key_id(base))?.is_none() && secret(&keychain_slot(&id)?)?.is_none());
        Ok(())
    }
    #[test]
    fn invalid_sessions_recover_without_requesting_credentials() -> Result<()> {
        let id = "5".repeat(64);
        let slot = keychain_slot(&id)?;
        assert!(needs_reconnect(&session(&id).err().unwrap()));
        set_secret(&slot, Some("{invalid"))?;
        assert!(needs_reconnect(&session(&id).err().unwrap()));
        set_secret(&slot, None)?;
        for error in [
            "invalid_grant",
            "invalid_refresh_token",
            "token_expired",
            "refresh_token_expired",
            "refresh_token_invalidated",
            "refresh_token_reused",
        ] {
            assert!(invalid_refresh(&serde_json::json!({"error":error})));
            assert!(invalid_refresh(
                &serde_json::json!({"error":{"code":error}})
            ));
        }
        for error in [
            "invalid_client",
            "temporarily_unavailable",
            "server_error",
            "unknown",
        ] {
            assert!(!invalid_refresh(&serde_json::json!({"error":error})));
        }
        let mut s = Session {
            host_id: "host".into(),
            client_id: "issued".into(),
            subject: "unverified".into(),
            email: "consent@test.invalid".into(),
            id_token: "hint".into(),
            access_token: "mock-access".into(),
            refresh_token: "mock-refresh".into(),
            scope: "openid profile".into(),
            expires_at: now() + 300,
        };
        let id = s.id();
        save(&s)?;
        let saved = session(&id)?;
        assert!(!permitted(&saved.scope));
        let q = authorization_query(&s.host_id, Some(&s))?;
        assert_eq!(q["prompt"], "consent");
        assert_eq!(q["client_id"], "issued");
        assert!(clear_tokens(&mut s)?);
        let saved = session(&id)?;
        assert_eq!(saved.client_id, "issued");
        assert!(
            saved.access_token.is_empty()
                && saved.refresh_token.is_empty()
                && saved.id_token.is_empty()
        );
        Ok(())
    }
    #[test]
    fn process_only_keys_cannot_revert_to_an_old_record() -> Result<()> {
        let base = "https://temporary.test.invalid/v1";
        set_secret(&key_id(base), Some("old-test-key"))?;
        let mut s = Settings {
            base_url: base.into(),
            api_session_only: true,
            ..Settings::default()
        };
        assert!(connection(&s).is_err());
        set_secret(&key_id(base), None)?;
        let tmp = tempfile::tempdir()?;
        let store = Store::at(tmp.path().to_owned())?;
        s.provider = Provider::ChatGPT;
        s.remember_registration("4".repeat(64), "test".into());
        s.chatgpt_session_only = true;
        assert!(upgrade_account(&store, &mut s).is_err());
        assert!(
            s.chatgpt_account.is_none()
                && s.registrations.is_empty()
                && s.provider == Provider::ChatGPT
        );
        Ok(())
    }
    #[test]
    fn separate_model_lists() -> Result<()> {
        let input = serde_json::json!({"models":[{"visibility":"list","slug":"model","display_name":"Text"},{"slug":"not-visible"}],"data":[{"id":"test"}]});
        assert_eq!(
            parse_models(&input, true)?,
            [("model".into(), "Text".into())]
        );
        assert_eq!(
            parse_models(&input, false)?,
            [("test".into(), "test".into())]
        );
        assert!(models("https://other.example/v1", "", Some("test")).is_err());
        Ok(())
    }
}
