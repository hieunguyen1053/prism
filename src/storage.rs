use anyhow::{Context, Result};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{fs, path::PathBuf, rc::Rc};

#[derive(Clone)]
pub struct Store {
    pub(crate) db: Rc<Connection>,
    pub home: PathBuf,
}
pub fn home() -> PathBuf {
    std::env::var_os("PRISM_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            dirs::data_dir()
                .unwrap_or_else(std::env::temp_dir)
                .join("Prism")
        })
}
impl Store {
    pub fn open() -> Result<Self> {
        Self::at(home())
    }
    pub(crate) fn at(home: PathBuf) -> Result<Self> {
        fs::create_dir_all(&home)?;
        let db = Connection::open(home.join("prism.sqlite3")).context("Open Prism database")?;
        db.execute_batch("PRAGMA journal_mode=WAL; PRAGMA secure_delete=ON; CREATE TABLE IF NOT EXISTS state (key TEXT PRIMARY KEY, data BLOB NOT NULL);
        CREATE TABLE IF NOT EXISTS chats (id TEXT PRIMARY KEY, project TEXT NOT NULL, title TEXT NOT NULL, updated INTEGER NOT NULL, body BLOB NOT NULL);
        CREATE INDEX IF NOT EXISTS by_project ON chats(project,updated DESC);")?;
        Ok(Self {
            db: Rc::new(db),
            home,
        })
    }
    pub fn get<T: DeserializeOwned + Default>(&self, key: &str) -> T {
        let data: Result<Option<Vec<u8>>, _> = self
            .db
            .query_row("SELECT data FROM state WHERE key=?1", [key], |r| r.get(0))
            .optional();
        match data {
            Ok(Some(data)) => serde_json::from_slice(&data).unwrap_or_else(|e| {
                eprintln!("Prism settings: {e}");
                T::default()
            }),
            Ok(None) => T::default(),
            Err(e) => {
                eprintln!("Prism storage: {e}");
                T::default()
            }
        }
    }
    pub fn set(&self, key: &str, value: &impl Serialize) -> Result<()> {
        self.db.execute("INSERT INTO state (key,data) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET data=excluded.data",params![key,serde_json::to_vec(value)?])?;
        Ok(())
    }
    pub fn host_id(&self) -> Result<String> {
        self.db.execute(
            "INSERT OR IGNORE INTO state (key,data) VALUES('chatgpt_host',?1)",
            [serde_json::to_vec(&format!(
                "urn:uuid:{}",
                uuid::Uuid::new_v4()
            ))?],
        )?;
        self.get::<Option<String>>("chatgpt_host")
            .context("Unable to load the local ChatGPT host identifier")
    }
    pub fn remember(&self, root: PathBuf) -> Result<()> {
        let mut recents = self.get::<Vec<PathBuf>>("recent");
        recents.retain(|f| f != &root);
        recents.insert(0, root);
        recents.truncate(10);
        self.set("recent", &recents)
    }
}

#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Eq, Debug)]
pub enum Provider {
    #[default]
    Compatible,
    ChatGPT,
}
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Keymap {
    Vim,
    Emacs,
    #[default]
    #[serde(other)]
    Default,
}
#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub language: crate::i18n::Language,
    pub theme: String,
    pub keymap: Keymap,
    pub font_size: u8,
    pub auto_format: bool,
    pub realtime: bool,
    pub spelling: bool,
    pub hover: bool,
    pub nowrap: bool,
    pub invert_pdf: bool,
    pub pdf_zoom_shortcuts: bool,
    pub hide_files: bool,
    pub patterns: String,
    pub local_history: crate::local_history::Options,
    pub sidebar: f32,
    pub editor: f32,
    pub app_zoom: f32,
    pub api_session_only: bool,
    pub chatgpt_session_only: bool,
    pub plan_disabled: bool,
    pub provider: Provider,
    pub base_url: String,
    pub use_responses: bool,
    pub web_search: bool,
    pub automatic_update_checks: bool,
    pub models: Vec<String>,
    pub model: String,
    pub chatgpt_account: Option<String>,
    pub registrations: Vec<(String, String)>,
    pub plan_models: Vec<(String, String)>,
    pub chatgpt_model: String,
    pub favorites: Vec<String>,
    pub effort: String,
    pub chatgpt_seen: bool,
    pub github_user: Option<crate::github::Account>,
    pub zotero_user: Option<(String, String)>,
    pub zotero_session_only: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            api_session_only: false,
            chatgpt_session_only: false,
            plan_disabled: false,
            language: Default::default(),
            theme: "Light".into(),
            keymap: Keymap::Default,
            font_size: 14,
            auto_format: false,
            realtime: true,
            spelling: false,
            hover: true,
            nowrap: false,
            invert_pdf: false,
            pdf_zoom_shortcuts: true,
            hide_files: false,
            patterns: include_str!("../assets/patterns.txt").trim_end().into(),
            local_history: Default::default(),
            sidebar: 0.,
            editor: 0.,
            app_zoom: 1.,
            provider: Provider::Compatible,
            base_url: "https://api.openai.com/v1".into(),
            use_responses: true,
            web_search: true,
            automatic_update_checks: true,
            model: String::new(),
            models: vec![],
            chatgpt_account: None,
            registrations: vec![],
            plan_models: Vec::new(),
            chatgpt_model: String::new(),
            favorites: vec![],
            effort: "high".into(),
            chatgpt_seen: false,
            github_user: None,
            zotero_user: None,
            zotero_session_only: false,
        }
    }
}
impl Settings {
    pub fn disconnect_plan(&mut self) {
        self.chatgpt_account = None;
        self.chatgpt_session_only = false;
        self.plan_disabled = false;
        self.plan_models.clear();
        self.chatgpt_model.clear();
        // Do not switch the provider. Using an API key always requires a separate choice.
    }
    pub fn remember_registration(&mut self, id: String, label: String) {
        if let Some(pair) = self.registrations.iter_mut().find(|r| r.0 == id) {
            pair.1 = label
        } else {
            self.registrations.push((id.clone(), label))
        }
        self.chatgpt_account = Some(id);
    }
    pub fn registration_label(&self) -> Option<&str> {
        let id = self.chatgpt_account.as_ref()?;
        self.registrations
            .iter()
            .find(|(key, _)| key == id)
            .map(|(_, s)| s.as_str())
            .or(Some("ChatGPT"))
    }
    pub fn current_model(&self) -> &str {
        if self.provider == Provider::ChatGPT {
            &self.chatgpt_model
        } else {
            &self.model
        }
    }
}
