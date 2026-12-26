//! Local conversation archive, attachments and editor command expansion.
use crate::{
    reader::{self, Document, Part},
    storage::{Provider, Settings, Store},
};
use anyhow::{Result, ensure};
use chrono::Utc;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

pub mod passage;
pub mod research;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transcription {
    Table,
    Equation,
}
impl Transcription {
    pub fn prompt(self) -> &'static str {
        match self {
            Self::Table => {
                "Transcribe the selected image as a LaTeX table. Preserve headings, merged cells, alignment, units, numbers and notes. Mark unreadable cells with % uncertain comments on separate lines. Return the code and any required packages in chat for review. Leave project files unchanged."
            }
            Self::Equation => {
                "Transcribe the selected image as LaTeX math. Preserve alignment, line breaks, delimiters, equation numbers, indices and operators. Mark uncertain symbols explicitly in separate LaTeX comments and explain plausible alternatives. Return the code and any required packages in chat for review. Leave project files unchanged."
            }
        }
    }
}

const TEXT_LIMIT: usize = 512 * 1024;
const IMAGE_LIMIT: usize = 10 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PermissionMode {
    ReadOnly,
    #[default]
    AskForApproval,
    FullAccess,
}

impl PermissionMode {
    fn is_temporary(&self) -> bool {
        *self == Self::FullAccess
    }
}

/// Read grants belong to the live chat. Keep empty slots so removing a
/// folder can never redirect an earlier external_N/ reference to another one.
#[derive(Clone, Default)]
pub struct SharedFolders(Vec<Option<PathBuf>>);

impl SharedFolders {
    pub fn add(&mut self, path: PathBuf) -> bool {
        if self.0.iter().flatten().any(|p| *p == path) {
            return false;
        }
        self.0.push(Some(path));
        true
    }

    pub fn remove(&mut self, index: usize) {
        if let Some(slot) = self.0.get_mut(index) {
            *slot = None;
        }
    }

    pub fn get(&self, index: usize) -> Option<&PathBuf> {
        self.0.get(index)?.as_ref()
    }

    pub fn iter(&self) -> impl Iterator<Item = (usize, &PathBuf)> {
        self.0
            .iter()
            .enumerate()
            .filter_map(|(i, slot)| Some((i, slot.as_ref()?)))
    }
}

/// A chat can grant read access to one file, never to its containing folder.
/// This capability and the rendered pages are deliberately absent from SQLite.
#[derive(Clone, Debug)]
pub struct FileReference {
    pub alias: String,
    path: PathBuf,
    digest: [u8; 32],
}
impl FileReference {
    pub fn open(&self) -> Result<Document> {
        let bytes = reader::bytes(&self.path)?;
        ensure!(
            <[u8; 32]>::from(Sha256::digest(&bytes)) == self.digest,
            "Attachment changed. Ask the author to attach it again."
        );
        Document::parse(&self.path, bytes)
    }
}

#[derive(Clone, Serialize, Deserialize, Debug, Default)]
pub struct Attachment {
    pub label: String,
    pub text: String,
    pub image: Option<String>,
    #[serde(skip)]
    pub resolved: Option<Vec<String>>,
    #[serde(skip)]
    pub evidence: bool,
    #[serde(skip)]
    pub journal: Option<[u8; 32]>,
    #[serde(skip)]
    pub builtin: Option<research::Builtin>,
    #[serde(skip)]
    pub project_file: Option<String>,
    #[serde(skip)]
    pub unavailable: bool,
    #[serde(skip)]
    pub transcription: Option<Transcription>,
    #[serde(skip)]
    pub passage: Option<passage::Passage>,
    /// Remove the prepared prompt with its pin only while it is still intact.
    #[serde(skip)]
    pub instruction: Option<String>,
    #[serde(skip)]
    pub reference: Option<FileReference>,
    #[serde(skip)]
    pub inline: std::sync::Arc<[Part]>,
}
impl Attachment {
    pub fn text(label: String, text: String) -> Self {
        Self {
            label,
            text,
            ..Self::default()
        }
    }
    pub fn image(label: String, bytes: &[u8]) -> Result<Self> {
        ensure!(
            bytes.len() <= IMAGE_LIMIT,
            "Image is too large (10 MB maximum)"
        );
        Ok(Self {
            label,
            image: Some(reader::image_url(bytes)?),
            ..Self::default()
        })
    }
    pub fn image_bytes(&self) -> usize {
        self.image.as_ref().map_or(0, String::len)
            + self.inline.iter().map(Part::image_bytes).sum::<usize>()
    }

    pub fn file(label: String, path: &Path, project_rel: Option<&str>) -> Result<Self> {
        let bytes = reader::bytes(path)?;
        let reference = project_rel.is_none().then(|| FileReference {
            alias: format!("attachment_{}/{}", uuid::Uuid::new_v4(), label),
            path: path.to_owned(),
            digest: Sha256::digest(&bytes).into(),
        });
        let alias = project_rel.unwrap_or_else(|| &reference.as_ref().unwrap().alias);
        let doc = Document::parse(path, bytes)?;
        let mut pin = Self {
            label,
            project_file: project_rel.map(String::from),
            ..Self::default()
        };
        match doc {
            Document::Image(url) => pin.image = Some(url),
            Document::Text(text) | Document::Markdown(text) if text.len() <= TEXT_LIMIT => {
                pin.text = text;
            }
            _ => {
                let info = match &doc {
                    Document::Pdf(_, info) => {
                        if info.page_count <= reader::INLINE_PAGES {
                            match doc.read(None, None, None, || Ok(())) {
                                Ok(pages) => pin.inline = pages.parts.into(),
                                Err(e) if e.is::<reader::PagesTooLarge>() => {}
                                Err(e) => return Err(e),
                            }
                        }
                        reader::pdf_summary(info)
                    }
                    _ => "Large document".into(),
                };
                pin.text = format!("{info}. Read using file_path={alias:?}.");
                if matches!(doc, Document::Pdf(..)) && pin.inline.is_empty() {
                    pin.text
                        .push_str(" Request a page range, for example pages=\"1-3\".");
                }
                pin.reference = reference;
            }
        }
        Ok(pin)
    }
}
#[derive(Default, Clone, Serialize, Deserialize, PartialEq, Debug)]
pub enum Role {
    User,
    #[default]
    Assistant,
    Tool,
    Status,
    Question,
    Answer,
}
#[derive(Default, Clone, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct Message {
    pub role: Role,
    pub text: String,
    pub context: Vec<Attachment>,
    pub detail: String,
}
impl Message {
    pub fn new(role: Role, text: impl Into<String>) -> Self {
        Self {
            role,
            text: text.into(),
            ..Self::default()
        }
    }
}
#[derive(Default, Clone, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct Conversation {
    pub id: String,
    pub title: String,
    pub scope: String,
    #[serde(skip_serializing_if = "PermissionMode::is_temporary")]
    pub permission_mode: PermissionMode,
    pub messages: Vec<Message>,
    /// Hashes of versions seen by Read or written in this live conversation.
    /// Restoring an archived chat always requires a fresh read.
    #[serde(skip)]
    pub observed: Arc<Mutex<HashMap<String, [u8; 32]>>>,
    pub tokens: u64,
    pub limit: u64,
}
pub struct Summary {
    pub id: String,
    pub title: String,
    pub time: i64,
}
impl Summary {
    pub fn ago(&self) -> String {
        crate::i18n::ago(self.time)
    }
}
/// Endpoint changes or a different account must never silently replay the previous transcript.
pub fn scope(settings: &Settings) -> String {
    let authority = match settings.provider {
        Provider::Compatible => format!("api:{}", settings.base_url),
        Provider::ChatGPT => format!(
            "plan:{}",
            settings.chatgpt_account.as_deref().unwrap_or_default()
        ),
    };
    format!("{:x}", Sha256::digest(authority.as_bytes()))
}
impl Conversation {
    pub fn begin(title: &str, settings: &Settings) -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            title: title
                .lines()
                .find(|s| !s.trim().is_empty())
                .unwrap_or("Untitled session")
                .trim_matches(['#', ' '])
                .chars()
                .take(80)
                .collect(),
            scope: scope(settings),
            ..Self::default()
        }
    }
    pub fn save(&self, root: &Path, store: &Store) -> Result<()> {
        if self.id.is_empty() {
            return Ok(());
        }
        store.db.execute("INSERT INTO chats (id,project,title,updated,body) VALUES(?1,?2,?3,?4,?5)
                  ON CONFLICT(id) DO UPDATE SET title=excluded.title,updated=excluded.updated,body=excluded.body",
            params![self.id,root.to_string_lossy(),self.title,Utc::now().timestamp(),serde_json::to_vec(self)?])?;
        Ok(())
    }
    pub fn list(root: &Path, store: &Store) -> Result<Vec<Summary>> {
        let mut q = store.db.prepare(
            "SELECT id,title,updated FROM chats WHERE project=?1 ORDER BY updated DESC,rowid DESC",
        )?;
        Ok(q.query_map([root.to_string_lossy()], |r| {
            Ok(Summary {
                id: r.get(0)?,
                title: r.get(1)?,
                time: r.get(2)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?)
    }
    pub fn load(id: &str, root: &Path, store: &Store) -> Result<Self> {
        let (title, body): (String, Vec<u8>) = store.db.query_row(
            "SELECT title,body FROM chats WHERE project=?1 AND id=?2",
            params![root.to_string_lossy(), id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let mut chat: Self = serde_json::from_slice(&body)?;
        // Older archives may contain a one-session grant. Opening one must
        // require the same explicit confirmation as starting a new chat.
        if chat.permission_mode.is_temporary() {
            chat.permission_mode = PermissionMode::AskForApproval;
        }
        chat.title = title;
        // A previous Prism build scoped conversations by the single account's
        // email. Bind those records only to the verified original registration.
        if let Some(scope) =
            store.get::<Option<String>>(&format!("conversation-migration:{}", chat.scope))
        {
            chat.scope = scope;
        }
        Ok(chat)
    }
    pub fn rename(id: &str, root: &Path, store: &Store, title: &str) -> Result<()> {
        ensure!(!title.trim().is_empty(), "Choose a session name");
        store.db.execute(
            "UPDATE chats SET title=?1 WHERE project=?2 AND id=?3",
            params![title.trim(), root.to_string_lossy(), id],
        )?;
        Ok(())
    }
    pub fn delete(id: &str, root: &Path, store: &Store) -> Result<()> {
        store.db.execute(
            "DELETE FROM chats WHERE project=?1 AND id=?2",
            params![root.to_string_lossy(), id],
        )?;
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub struct Slash {
    pub name: String,
    pub desc: String,
    pub body: String,
    pub allowed: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct Skill {
    pub name: String,
    pub slash: String,
    pub builtin: Option<research::Builtin>,
    pub description: String,
    pub instructions: String,
}

fn parse_skill(path: &Path, contents: &str) -> Skill {
    let fallback = path
        .parent()
        .and_then(Path::file_name)
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Skill".into());
    let (header, body) = contents
        .strip_prefix("---\n")
        .and_then(|rest| rest.split_once("\n---\n"))
        .map(|(header, body)| (Some(header), body))
        .unwrap_or((None, contents));
    let mut name = fallback;
    let mut description = String::new();
    if let Some(header) = header {
        for line in header.lines() {
            if let Some(value) = line.strip_prefix("name:") {
                let value = value.trim().trim_matches(['"', '\'']);
                if !value.is_empty() {
                    name = value.into();
                }
            } else if let Some(value) = line.strip_prefix("description:") {
                description = value.trim().trim_matches(['"', '\'']).into();
            }
        }
    }
    Skill {
        name,
        slash: String::new(),
        builtin: None,
        description,
        instructions: body.trim().into(),
    }
}

fn add_skill_scope(path: &Path, list: &mut Vec<Skill>) {
    if !path.is_dir()
        || path
            .symlink_metadata()
            .is_ok_and(|metadata| metadata.file_type().is_symlink())
    {
        return;
    }
    for entry in walkdir::WalkDir::new(path)
        .max_depth(4)
        .follow_links(false)
        .sort_by_file_name()
        .into_iter()
        .flatten()
    {
        if entry.file_name() != "SKILL.md"
            || !entry.file_type().is_file()
            || entry
                .metadata()
                .map_or(true, |metadata| metadata.len() > TEXT_LIMIT as u64)
        {
            continue;
        }
        if let Ok(contents) = fs::read_to_string(entry.path()) {
            let skill = parse_skill(entry.path(), &contents);
            if !skill.name.is_empty()
                && !list
                    .iter()
                    .any(|existing| existing.name.eq_ignore_ascii_case(&skill.name))
            {
                list.push(skill);
            }
        }
    }
}

pub fn skills(root: &Path, home: Option<PathBuf>, commands: &[Slash]) -> Vec<Skill> {
    let mut list = research::ACTIONS.iter().map(|s| s.skill()).collect();
    for base in [root.join(".agents/skills"), root.join(".codex/skills")] {
        add_skill_scope(&base, &mut list);
    }
    if let Some(home) = home {
        for base in [home.join(".agents/skills"), home.join(".codex/skills")] {
            add_skill_scope(&base, &mut list);
        }
    }
    // Keep existing commands callable even when a skill has the same name.
    let mut used: HashSet<_> = commands.iter().map(|cmd| cmd.name.to_lowercase()).collect();
    for skill in &mut list {
        let base = skill
            .name
            .split_whitespace()
            .collect::<Vec<_>>()
            .join("-")
            .to_lowercase();
        let mut key = base.clone();
        let mut suffix = 2;
        while !used.insert(key.clone()) {
            key = format!("{base}-{suffix}");
            suffix += 1;
        }
        skill.slash = key;
    }
    list
}

impl Slash {
    fn parse(name: String, contents: String) -> Self {
        let contents = contents.replace("\r\n", "\n");
        let mut desc = String::new();
        let mut allowed = Vec::new();
        let mut body = contents.as_str();
        if let Some((header, rest)) = contents
            .strip_prefix("---\n")
            .and_then(|s| s.split_once("\n---\n"))
        {
            body = rest;
            let mut listing = false;
            for line in header.lines() {
                if let Some(v) = line.strip_prefix("description:") {
                    desc = v.trim().trim_matches(['"', '\'']).into();
                }
                if let Some(v) = line.strip_prefix("allowed-tools:") {
                    listing = true;
                    allowed.extend(
                        v.split([',', ' ', '[', ']'])
                            .filter(|s| !s.is_empty())
                            .map(String::from),
                    );
                } else if listing && let Some(v) = line.trim().strip_prefix("- ") {
                    allowed.push(v.trim().to_string());
                } else {
                    listing = false;
                }
            }
        }
        Self {
            name,
            desc,
            body: body.trim().into(),
            allowed,
        }
    }
    pub fn expand(&self, arguments: &str) -> String {
        if self.body.contains("$ARGUMENTS") {
            self.body.replace("$ARGUMENTS", arguments)
        } else {
            format!("{}\n{}", self.body, arguments).trim().to_string()
        }
    }
}
fn add_scope(path: &Path, list: &mut Vec<Slash>) {
    if !path.is_dir() || path.is_symlink() || path.parent().is_some_and(Path::is_symlink) {
        return;
    }
    for item in walkdir::WalkDir::new(path)
        .sort_by_file_name()
        .into_iter()
        .filter_entry(|e| !e.file_name().to_string_lossy().starts_with('.'))
        .flatten()
    {
        let p = item.path();
        if !item.file_type().is_file()
            || !p.extension().is_some_and(|x| x == "md")
            || item
                .metadata()
                .map_or(true, |m| m.len() > TEXT_LIMIT as u64)
        {
            continue;
        }
        if let Ok(contents) = fs::read_to_string(p)
            && let Ok(rel) = p.strip_prefix(path)
        {
            let name = rel.with_extension("").to_string_lossy().replace('/', ":");
            if !list.iter().any(|cmd| cmd.name == name) {
                list.push(Slash::parse(name, contents));
            }
        }
    }
}
pub fn commands(root: &Path, home: Option<PathBuf>) -> Vec<Slash> {
    let mut list=vec![
        Slash{name:"add-dir".into(),desc:"Add additional working directories".into(),body:String::new(),allowed:vec![]},
        Slash{name:"init".into(),desc:"Initialize project with AGENTS.md guide".into(),body:"Inspect this LaTeX project. Create or update AGENTS.md with a concise project guide, build steps, files and writing conventions. Preserve existing guidance.".into(),allowed:vec![]},
        Slash{name:"review".into(),desc:"Request code review".into(),body:"Review this project for LaTeX errors, logical issues, citation problems, and inconsistencies. Report concrete findings with files and line numbers. Do not change any files.".into(),allowed:vec!["Read".into(),"Glob".into(),"Grep".into()]},
    ];
    add_scope(&root.join(".prism/commands"), &mut list);
    if let Some(home) = home {
        add_scope(&home.join(".prism/commands"), &mut list);
    }
    list
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_non_elevated_modes_survive_reopening_a_chat() -> Result<()> {
        use PermissionMode::*;
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let store = Store::at(root.into())?;
        let mut chat = Conversation::begin("Writing", &Settings::default());
        for mode in [ReadOnly, AskForApproval, FullAccess] {
            chat.permission_mode = mode;
            chat.save(root, &store)?;
            let reopened = Conversation::load(&chat.id, root, &store)?;
            assert_eq!(chat.permission_mode, mode);
            assert_eq!(
                reopened.permission_mode,
                if mode == ReadOnly {
                    ReadOnly
                } else {
                    AskForApproval
                }
            );
        }
        let mut old = serde_json::to_value(&chat)?;
        assert!(old.get("permission_mode").is_none());
        old["permission_mode"] = serde_json::to_value(FullAccess)?;
        store.db.execute(
            "UPDATE chats SET body=?1 WHERE id=?2",
            params![serde_json::to_vec(&old)?, chat.id],
        )?;
        assert_eq!(
            Conversation::load(&chat.id, root, &store)?.permission_mode,
            AskForApproval
        );
        Ok(())
    }

    #[test]
    fn removing_a_shared_folder_does_not_reassign_its_alias() {
        let mut folders = SharedFolders::default();
        assert!(folders.add("Articles".into()));
        assert!(!folders.add("Articles".into()));
        assert!(folders.add("Notes".into()));
        folders.remove(0);
        assert!(folders.add("Data".into()));
        assert!(folders.get(0).is_none());
        assert_eq!(folders.get(1).unwrap(), Path::new("Notes"));
        assert_eq!(folders.iter().map(|(i, _)| i).collect::<Vec<_>>(), [1, 2]);
    }

    #[test]
    fn local_sessions_are_project_scoped() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = Store::at(dir.path().into())?;
        let a = dir.path().join("a");
        let b = dir.path().join("b");
        let mut prefs = Settings::default();
        let mut c = Conversation::begin("## Testing", &prefs);
        c.messages.push(Message::new(Role::User, "Test tiếng Việt"));
        c.save(&a, &store)?;
        assert_eq!(Conversation::list(&a, &store)?[0].title, "Testing");
        assert!(Conversation::list(&b, &store)?.is_empty());
        assert!(Conversation::load(&c.id, &b, &store).is_err());
        Conversation::rename(&c.id, &a, &store, "Renamed")?;
        let reopened = Conversation::load(&c.id, &a, &store)?;
        assert_eq!(reopened.title, "Renamed");
        assert_eq!(reopened.messages[0].text, "Test tiếng Việt");
        prefs.base_url = "http://localhost:1234/v1".into();
        assert_ne!(scope(&prefs), c.scope);
        Conversation::delete(&c.id, &a, &store)?;
        assert!(Conversation::list(&a, &store)?.is_empty());
        Ok(())
    }
    #[test]
    fn skills_have_distinct_slash_names_and_keep_project_precedence() -> Result<()> {
        let root = tempfile::tempdir()?;
        let home = tempfile::tempdir()?;
        for (base, path, name, body) in [
            (
                root.path(),
                ".agents/skills/style",
                "House Style",
                "Project",
            ),
            (root.path(), ".codex/skills/check", "review", "Review skill"),
            (
                home.path(),
                ".codex/skills/style",
                "house style",
                "Personal",
            ),
            (home.path(), ".agents/skills/other", "House-Style", "Other"),
        ] {
            let dir = base.join(path);
            fs::create_dir_all(&dir)?;
            fs::write(
                dir.join("SKILL.md"),
                format!("---\nname: {name}\n---\n{body}"),
            )?;
        }
        let commands = commands(root.path(), None);
        let skills = skills(root.path(), Some(home.path().into()), &commands);
        assert_eq!(
            skills.iter().map(|s| s.slash.as_str()).collect::<Vec<_>>(),
            [
                "literature-review",
                "citation-verification",
                "ai-reviewer",
                "journal-formatting",
                "house-style",
                "review-2",
                "house-style-2"
            ]
        );
        assert_eq!(skills[4].instructions, "Project");
        assert!(skills[4].builtin.is_none());
        Ok(())
    }
    #[test]
    fn slash_commands_are_scoped_and_inert() -> Result<()> {
        let d = tempfile::tempdir()?;
        let path = d.path().join(".prism/commands/write");
        fs::create_dir_all(&path)?;
        fs::write(
            path.join("draft.md"),
            "---\ndescription: Test\nallowed-tools:\n  - Read\n  - Glob\n---\nWrite $ARGUMENTS",
        )?;
        let cmd = commands(d.path(), None).pop().unwrap();
        assert_eq!(cmd.name, "write:draft");
        assert_eq!(cmd.desc, "Test");
        assert_eq!(cmd.allowed, ["Read", "Glob"]);
        assert_eq!(cmd.expand("tiếng Việt"), "Write tiếng Việt");
        Ok(())
    }
}
