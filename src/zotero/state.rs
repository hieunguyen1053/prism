//! Local per-project reference preferences. Never load account permissions from project files.
use super::{Library, Paper};
use crate::{
    bibliography::{self, Record},
    storage::{Settings, Store},
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, path::Path};

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Options {
    pub simple: bool,
    pub main: Option<String>,
    pub accounts: BTreeMap<String, Selection>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Selection {
    pub enabled: bool,
    pub libraries: Vec<Library>,
    pub agent: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scope {
    pub owner: String,
    pub libraries: Vec<Library>,
}

impl Options {
    pub fn load(store: &Store, root: &Path) -> Self {
        store.get(&format!("references:{}", root.display()))
    }
    pub fn save(&self, store: &Store, root: &Path) -> Result<()> {
        store.set(&format!("references:{}", root.display()), self)
    }
    pub fn scope(&self, settings: &Settings, agent: bool) -> Option<Scope> {
        let (owner, _) = settings.zotero_user.as_ref()?;
        let s = self.accounts.get(owner)?;
        if self.simple || !s.enabled || s.libraries.is_empty() || (agent && !s.agent) {
            return None;
        }
        Some(Scope {
            owner: owner.clone(),
            libraries: s.libraries.clone(),
        })
    }
}

/// Only recent bibliographic entries, never credentials, attachments, notes or the search query.
#[derive(Default, Serialize, Deserialize)]
pub struct Cache(Vec<(String, String)>);

impl Cache {
    fn key(root: &Path, owner: &str, library: &Library) -> String {
        format!("zotero-cache:{}:{owner}:{}", root.display(), library.id)
    }

    pub fn load(store: &Store, root: &Path, owner: &str, library: &Library) -> Self {
        store.get(&Self::key(root, owner, library))
    }

    pub fn records(self, library: &Library) -> Vec<(String, Record)> {
        self.0
            .into_iter()
            .filter_map(|(key, raw)| {
                Some((
                    key,
                    bibliography::records(library.label(), &raw, true).pop()?,
                ))
            })
            .collect()
    }

    pub fn update(&mut self, papers: &[Paper]) {
        self.0
            .retain(|(k, _)| !papers.iter().any(|p| p.item_key == *k));
        self.0.splice(
            ..0,
            papers
                .iter()
                .map(|p| (p.item_key.clone(), p.bibtex.clone())),
        );
        let mut bytes = 0;
        self.0.truncate(250);
        self.0.retain(|(_, raw)| {
            bytes += raw.len();
            bytes <= 2 * 1024 * 1024
        });
    }

    pub fn save(&self, store: &Store, root: &Path, owner: &str, library: &Library) -> Result<()> {
        store.set(&Self::key(root, owner, library), self)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Link {
    pub owner: String,
    pub library: Library,
    digest: [u8; 32],
}
impl Link {
    pub fn new(owner: String, library: Library, text: &str) -> Self {
        Self {
            owner,
            library,
            digest: Sha256::digest(text).into(),
        }
    }
    pub fn check(&self, owner: &str, text: &str) -> Result<()> {
        ensure!(
            self.owner == owner,
            "Connect the account that linked this bibliography."
        );
        ensure!(
            self.digest == <[u8; 32]>::from(Sha256::digest(text)),
            "The linked file changed outside Prism. Unlink it to keep your changes."
        );
        Ok(())
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Links(pub BTreeMap<String, Link>);
impl Links {
    pub fn load(store: &Store, root: &Path) -> Self {
        store.get(&format!("zotero-links:{}", root.display()))
    }
    pub fn save(&self, store: &Store, root: &Path) -> Result<()> {
        store.set(&format!("zotero-links:{}", root.display()), self)
    }
    pub fn contains(&self, path: &str) -> bool {
        self.0.contains_key(path)
    }
    pub fn writable(&self, root: &Path, path: &str) -> Result<()> {
        ensure!(
            !self.contains(path)
                && !self.0.keys().any(
                    |p| same_file::is_same_file(root.join(path), root.join(p)).unwrap_or(false)
                ),
            "Unlink {path} from Zotero before editing it."
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scope_is_opt_in_per_project_and_account() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let db = Store::at(root.join("db"))?;
        let mut prefs = Options::default();
        let mut settings = Settings {
            zotero_user: Some(("42".into(), "test".into())),
            ..Default::default()
        };
        assert!(prefs.scope(&settings, false).is_none());
        prefs.accounts.insert(
            "42".into(),
            Selection {
                enabled: true,
                libraries: vec![Library::personal("42")],
                agent: false,
            },
        );
        assert!(prefs.scope(&settings, false).is_some());
        assert!(prefs.scope(&settings, true).is_none());
        prefs.accounts.get_mut("42").unwrap().agent = true;
        prefs.save(&db, root)?;
        assert_eq!(Options::load(&db, root), prefs);
        assert!(
            Options::load(&db, &root.join("elsewhere"))
                .scope(&settings, true)
                .is_none()
        );
        assert!(prefs.scope(&settings, true).is_some());
        settings.zotero_user = Some(("43".into(), "other".into()));
        assert!(prefs.scope(&settings, true).is_none());
        settings.zotero_user = None;
        assert!(prefs.scope(&settings, false).is_none());
        Ok(())
    }
    #[test]
    fn links_protect_the_original_bytes_and_owner() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let db = Store::at(root.join("db"))?;
        let mut links = Links::default();
        let link = Link::new("42".into(), Library::personal("42"), "@book{x,}");
        links.0.insert("refs.bib".into(), link.clone());
        links.save(&db, root)?;
        assert_eq!(Links::load(&db, root).0["refs.bib"], link);
        link.check("42", "@book{x,}")?;
        assert!(link.check("42", "@book{y,}").is_err());
        assert!(link.check("2", "@book{x,}").is_err());
        assert!(links.writable(root, "refs.bib").is_err());
        links.writable(root, "other.bib")?;
        Ok(())
    }
}
