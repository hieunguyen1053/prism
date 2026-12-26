//! GitHub.com account setup and repository discovery. Only the public account
//! identity goes in Settings. Git commits, tags and notes remain local Git data.
use crate::{
    auth, net,
    vcs::{self, local, remote::Remote},
};
use anyhow::{Context, Result, bail, ensure};
use reqwest::blocking::{Client, RequestBuilder};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use zeroize::Zeroizing;

pub const VERIFY: &str = "https://github.com/login/device";
#[cfg(test)]
mod tests;

const DEVICE_GRANT: &str = "urn:ietf:params:oauth:grant-type:device_code";

pub fn configured_client() -> Option<String> {
    std::env::var("PRISM_GITHUB_CLIENT_ID")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| option_env!("PRISM_GITHUB_CLIENT_ID").map(str::to_owned))
        .filter(|s| !s.trim().is_empty())
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Account {
    id: u64,
    pub login: String,
}

impl Account {
    fn slot(&self) -> String {
        format!("github.com-{}", self.id)
    }
    pub fn disconnect(&self) -> Result<()> {
        auth::set_secret(&self.slot(), None)
    }
    pub(super) fn token(&self) -> Result<Zeroizing<String>> {
        let token =
            auth::secret(&self.slot())?.context("Reconnect GitHub in Settings → Integrations.")?;
        ensure!(
            valid_token(&token),
            "Reconnect GitHub in Settings → Integrations."
        );
        Ok(Zeroizing::new(token))
    }

    pub fn repository(&self, full_name: &str) -> Result<Repository> {
        let request = Repository {
            full_name: full_name.into(),
            private: true,
        };
        request.parts()?;
        let result: Repository =
            json(Api::new()?.request(&format!("/repos/{full_name}"), &self.token()?, false))?;
        ensure!(
            result.full_name.eq_ignore_ascii_case(full_name),
            "The repository has moved. Review the destination in Advanced Git."
        );
        Ok(result)
    }
    pub fn noreply(&self) -> String {
        format!("{}+{}@users.noreply.github.com", self.id, self.login)
    }

    pub fn repositories(&self) -> Result<Vec<Repository>> {
        Api::new()?.repositories(self)
    }

    pub fn owners(&self) -> Result<Vec<String>> {
        Api::new()?.owners(self)
    }

    pub fn import(&self, repo: &Repository, parent: &Path) -> Result<PathBuf> {
        let (_, name) = repo.parts()?;
        Remote::clone_into(&repo.endpoint()?, parent, name, Some(self))
    }

    pub fn create(&self, root: &Path, project: &NewRepository) -> Result<String> {
        Api::new()?.create(root, self, project)
    }
}

fn valid_token(value: &str) -> bool {
    !value.is_empty() && value.len() < 4096 && value.bytes().all(|b| b.is_ascii_graphic())
}

#[derive(Clone, Deserialize)]
pub struct Repository {
    pub full_name: String,
    pub private: bool,
}

fn valid_owner(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 100
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 100
        && !matches!(name, "." | "..")
        && ![".git", ".prism", ".lumen"]
            .iter()
            .any(|s| name.eq_ignore_ascii_case(s))
        && !name.ends_with('.')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

impl Repository {
    fn parts(&self) -> Result<(&str, &str)> {
        let (owner, name) = self
            .full_name
            .split_once('/')
            .context("Invalid repository name.")?;
        ensure!(
            valid_owner(owner) && valid_name(name),
            "Invalid GitHub repository."
        );
        Ok((owner, name))
    }
    fn endpoint(&self) -> Result<String> {
        self.parts()?;
        Ok(format!("https://github.com/{}.git", self.full_name))
    }
}

/// Only an exact GitHub HTTPS endpoint can use a linked GitHub account.
/// SSH, other hosts and local remotes use their existing Git credentials.
pub fn https_repository(endpoint: &str) -> bool {
    let Some(path) = endpoint.strip_prefix("https://github.com/") else {
        return false;
    };
    let path = path.trim_end_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    path.split_once('/')
        .is_some_and(|(owner, name)| valid_owner(owner) && valid_name(name))
}

#[derive(Clone)]
pub struct NewRepository {
    pub owner: String,
    pub name: String,
    pub description: String,
    pub private: bool,
}
impl NewRepository {
    pub fn validate(&self) -> Result<()> {
        ensure!(valid_owner(&self.owner), "Select a GitHub owner.");
        ensure!(
            valid_name(&self.name),
            "Use a repository name up to 100 characters with letters, numbers, dots, hyphens or underscores."
        );
        ensure!(
            self.description.chars().count() <= 350,
            "Shorten the description to 350 characters."
        );
        Ok(())
    }
}

pub struct Authorization {
    pub account: Account,
    token: Zeroizing<String>,
}
impl Authorization {
    pub fn save(self) -> Result<Account> {
        auth::set_secret(&self.account.slot(), Some(&self.token))?;
        Ok(self.account)
    }
}

pub struct Device {
    pub code: String,
    pub interval: Duration,
    expires: Instant,
    grant: Zeroizing<String>,
    client: String,
    api: Api,
}
impl Device {
    pub fn begin(client: String) -> Result<Self> {
        Api::new()?.begin(client)
    }
    pub fn poll(&mut self) -> Result<Option<Authorization>> {
        ensure!(
            Instant::now() < self.expires,
            "GitHub sign-in expired. Connect again."
        );
        #[derive(Deserialize)]
        struct Poll {
            access_token: Option<String>,
            error: Option<String>,
        }
        let answer: Poll = json(
            self.api
                .client
                .post(format!("{}/login/oauth/access_token", self.api.web))
                .form(&[
                    ("client_id", self.client.as_str()),
                    ("device_code", self.grant.as_str()),
                    ("grant_type", DEVICE_GRANT),
                ]),
        )?;
        match answer.error.as_deref() {
            Some("authorization_pending") => return Ok(None),
            Some("slow_down") => {
                self.interval += Duration::from_secs(5);
                return Ok(None);
            }
            Some("expired_token") => bail!("GitHub sign-in expired. Connect again."),
            Some("access_denied") => bail!("GitHub authorization was declined."),
            Some(_) => {
                bail!("GitHub sign-in failed. Check the OAuth client ID and Device Flow settings.")
            }
            None => {}
        }
        let token = Zeroizing::new(
            answer
                .access_token
                .filter(|v| valid_token(v))
                .context("GitHub did not return a valid token.")?,
        );
        let account: Account = json(self.api.request("/user", &token, false))?;
        ensure!(
            account.id != 0 && valid_owner(&account.login),
            "Invalid GitHub account."
        );
        Ok(Some(Authorization { account, token }))
    }
}

struct Api {
    client: Client,
    web: String,
    rest: String,
}

fn json<T: DeserializeOwned>(request: RequestBuilder) -> Result<T> {
    let response = request
        .header("Accept", "application/json")
        .send()
        .context("Could not reach GitHub. Check your network connection.")?;
    match response.status().as_u16() {
        200 | 201 => response.json().context("Unexpected response from GitHub."),
        401 => bail!(
            "GitHub authorization expired. Disconnect and reconnect in Settings → Integrations."
        ),
        403 | 429 => bail!(
            "GitHub denied access or reached a rate limit. Check permissions and try again later."
        ),
        404 => bail!("GitHub could not find this account or repository. Check access permissions."),
        422 => bail!("GitHub rejected this request. Check the repository name and owner."),
        code => bail!("GitHub request failed (HTTP {code})."),
    }
}

impl Api {
    fn new() -> Result<Self> {
        Ok(Self {
            client: net::client()?,
            web: "https://github.com".into(),
            rest: "https://api.github.com".into(),
        })
    }
    fn begin(self, client: String) -> Result<Device> {
        ensure!(
            !client.is_empty()
                && client.len() <= 128
                && client
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_'),
            "Enter the public client ID of a GitHub OAuth app with Device Flow enabled."
        );
        #[derive(Deserialize)]
        struct DeviceCode {
            device_code: String,
            user_code: String,
            verification_uri: String,
            expires_in: u64,
            interval: u64,
        }
        let data: DeviceCode = json(
            self.client
                .post(format!("{}/login/device/code", self.web))
                .form(&[("client_id", client.as_str()), ("scope", "repo read:org")]),
        )
        .context("GitHub could not start sign-in. Check the client ID and enable Device Flow.")?;
        ensure!(
            data.verification_uri == VERIFY
                && !data.device_code.is_empty()
                && !data.user_code.is_empty()
                && data.user_code.len() <= 32
                && data
                    .user_code
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
                && (1..=3600).contains(&data.expires_in)
                && (1..=300).contains(&data.interval),
            "Invalid GitHub device authorization response."
        );
        Ok(Device {
            api: self,
            client,
            code: data.user_code,
            grant: Zeroizing::new(data.device_code),
            expires: Instant::now() + Duration::from_secs(data.expires_in),
            interval: Duration::from_secs(data.interval),
        })
    }

    fn request(&self, path: &str, token: &str, post: bool) -> RequestBuilder {
        let url = format!("{}{path}", self.rest);
        let req = if post {
            self.client.post(url)
        } else {
            self.client.get(url)
        };
        req.bearer_auth(token)
            .header("X-GitHub-Api-Version", "2026-03-10")
    }

    fn pages<T: DeserializeOwned>(&self, token: &str, path: &str, filters: &str) -> Result<Vec<T>> {
        let mut all = Vec::new();
        for page in 1.. {
            let url = format!("{path}?per_page=100&page={page}{filters}");
            let items: Vec<T> = json(self.request(&url, token, false))?;
            let done = items.len() < 100;
            all.extend(items);
            if done {
                break;
            }
        }
        Ok(all)
    }

    fn repositories(&self, account: &Account) -> Result<Vec<Repository>> {
        let mut list = self.pages::<Repository>(
            &account.token()?,
            "/user/repos",
            "&sort=full_name&direction=asc",
        )?;
        list.retain(|repo| repo.parts().is_ok());
        list.sort_by_cached_key(|repo| repo.full_name.to_ascii_lowercase());
        list.dedup_by_key(|repo| repo.full_name.to_ascii_lowercase());
        Ok(list)
    }

    fn owners(&self, account: &Account) -> Result<Vec<String>> {
        #[derive(Deserialize)]
        struct Org {
            login: String,
        }
        let orgs = self.pages::<Org>(&account.token()?, "/user/orgs", "")?;
        let mut owners = vec![account.login.clone()];
        owners.extend(
            orgs.into_iter()
                .map(|org| org.login)
                .filter(|name| valid_owner(name)),
        );
        Ok(owners)
    }

    fn create(&self, root: &Path, account: &Account, project: &NewRepository) -> Result<String> {
        project.validate()?;
        let token = account.token()?;
        if !root.join(".git").exists() {
            local::init(root)?;
        }
        let repo = vcs::repository(root)?;
        ensure!(
            repo.remotes()?.is_empty(),
            "This project already has a remote. Refresh Sync to review it."
        );
        let path = if account.login == project.owner {
            "/user/repos".to_owned()
        } else {
            format!("/orgs/{}/repos", project.owner)
        };
        let body = serde_json::json!({
            "name": project.name,
            "description": project.description,
            "private": project.private,
            "auto_init": false
        });
        let created: Repository = json(self.request(&path, &token, true).json(&body))?;
        ensure!(
            created
                .full_name
                .eq_ignore_ascii_case(&format!("{}/{}", project.owner, project.name))
                && created.private == project.private,
            "Check the created repository on GitHub before connecting a remote."
        );
        let url = created.endpoint()?;
        repo.remote("origin", &url).with_context(|| {
            format!(
                "Created {} on GitHub. Could not add origin. Connect {url} in Git.",
                created.full_name
            )
        })?;
        Ok(created.full_name)
    }
}
