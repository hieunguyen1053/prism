//! Append-only discussion events live in an orphan Git history. Only these
//! events and their selected quotes can travel on the discussion branch.
pub use super::remote::Remote;
use super::{relative, repository, valid_path};
use anyhow::{Context, Result, bail, ensure};
use git2::{ErrorCode, Oid, Repository, Signature};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    ops::Range,
    path::Path,
};
use uuid::Uuid;

const LOCAL: &str = "refs/prism/comments";
const PUBLISHED: &str = "refs/heads/prism-comments";
const FILE: &str = "prism-comments.json";
const SCHEMA: &str = "prism-comments-v1";
const MAX_BYTES: usize = 8 * 1024 * 1024;
const MAX_EVENTS: usize = 8192;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Anchor {
    pub revision: String,
    pub path: String,
    pub line: usize,
    pub quote: String,
    start: usize,
    document: [u8; 32],
    context: [u8; 32],
}

// A hash distinguishes identical selections without publishing the text of
// adjacent paragraphs. Character boundaries matter for non-ASCII manuscripts.
fn context(source: &str, range: Range<usize>) -> [u8; 32] {
    let before = &source[..range.start];
    let from = before
        .char_indices()
        .rev()
        .nth(47)
        .map(|(i, _)| i)
        .unwrap_or(0);
    let after = &source[range.end..];
    let to = after
        .char_indices()
        .nth(48)
        .map(|(i, _)| i)
        .unwrap_or(after.len());
    Sha256::digest(&source.as_bytes()[from..range.end + to]).into()
}

impl Anchor {
    pub fn new(revision: &str, path: &str, source: &str, range: Range<usize>) -> Result<Self> {
        let quote = source
            .get(range.clone())
            .context("Select a valid passage.")?;
        let anchor = Self {
            revision: revision.into(),
            path: relative(path),
            line: 1 + source[..range.start]
                .bytes()
                .filter(|&b| b == b'\n')
                .count(),
            quote: quote.into(),
            start: range.start,
            document: Sha256::digest(source).into(),
            context: context(source, range),
        };
        anchor.validate()?;
        Ok(anchor)
    }
    fn validate(&self) -> Result<()> {
        ensure!(
            valid_path(&self.path)
                && crate::project::Kind::from_name(&self.path).is_some_and(|k| k.is_text())
                && self.revision.len() == 40
                && Oid::from_str(&self.revision).is_ok()
                && self.line > 0,
            "Select a visible project source in a committed Git checkout."
        );
        ensure!(
            !self.quote.trim().is_empty() && self.quote.len() <= 4096 && !self.quote.contains('\0'),
            "Select a passage of up to 4096 bytes."
        );
        Ok(())
    }

    pub fn locate(&self, source: &str) -> Option<Range<usize>> {
        let size = self.quote.len();
        let first = source.find(&self.quote)?;
        if source.rfind(&self.quote) == Some(first) {
            return Some(first..first + size);
        }
        if source.get(self.start..self.start.checked_add(size)?) == Some(&self.quote)
            && <[u8; 32]>::from(Sha256::digest(source)) == self.document
        {
            return Some(self.start..self.start + size);
        }
        let mut found = None;
        let mut offset = 0;
        // Include overlapping matches, and bound work on repeated characters.
        for _ in 0..256 {
            let Some(i) = source[offset..].find(&self.quote) else {
                return found;
            };
            let at = offset + i;
            let range = at..at + size;
            if context(source, range.clone()) == self.context {
                if found.is_some() {
                    return None;
                }
                found = Some(range);
            }
            offset = at + self.quote.chars().next()?.len_utf8();
        }
        None
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Change {
    Start(Anchor, String),
    Reply(String),
    Resolve(bool),
    Reattach(Anchor),
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Event {
    id: String,
    sequence: u64,
    thread: String,
    author: String,
    at: i64,
    change: Change,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Log {
    schema: String,
    events: Vec<Event>,
}

#[derive(Clone)]
pub struct Note {
    pub author: String,
    pub at: i64,
    pub body: String,
}
#[derive(Clone)]
pub struct Thread {
    pub id: String,
    pub anchor: Anchor,
    pub notes: Vec<Note>,
    pub resolved: bool,
}
pub struct Board {
    pub revision: String,
    pub author: String,
    pub threads: Vec<Thread>,
    pub remote: Option<Remote>,
    pub tip: Option<Oid>,
}

fn tip(repo: &Repository) -> Result<Option<Oid>> {
    match repo.refname_to_id(LOCAL) {
        Ok(id) => Ok(Some(id)),
        Err(e) if e.code() == ErrorCode::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}
fn contents(repo: &Repository, id: Oid) -> Result<Oid> {
    let commit = repo.find_commit(id)?;
    let tree = commit.tree()?;
    ensure!(
        tree.len() == 1 && commit.parent_count() <= 2,
        "Unrecognized discussion history."
    );
    let entry = tree
        .get_name(FILE)
        .context("Not a Prism discussion branch.")?;
    ensure!(
        entry.filemode() == 0o100644 && repo.odb()?.read_header(entry.id())?.0 <= MAX_BYTES,
        "Invalid discussion file."
    );
    Ok(entry.id())
}

fn read(repo: &Repository, id: Option<Oid>) -> Result<Vec<Event>> {
    let Some(id) = id else { return Ok(vec![]) };
    let blob = repo.find_blob(contents(repo, id)?)?;
    let log: Log = serde_json::from_slice(blob.content()).context("Invalid discussion history.")?;
    ensure!(log.schema == SCHEMA, "Unsupported discussion format.");
    threads(&log.events)?;
    Ok(log.events)
}

fn threads(events: &[Event]) -> Result<Vec<Thread>> {
    ensure!(events.len() <= MAX_EVENTS, "Too many discussion events.");
    let mut seen = HashSet::new();
    let mut slots = HashMap::<&str, usize>::new();
    let mut threads = Vec::<Thread>::new();
    let mut prior = 0;
    for event in events {
        ensure!(
            event.sequence >= prior
                && event.sequence > 0
                && event.sequence <= MAX_EVENTS as u64
                && seen.insert(&event.id)
                && Uuid::parse_str(&event.id).is_ok()
                && !event.author.trim().is_empty()
                && event.author.len() <= 256
                && !event.author.chars().any(char::is_control),
            "Invalid discussion event."
        );
        prior = event.sequence;
        let note = |body: &String| -> Result<Note> {
            ensure!(
                !body.trim().is_empty() && body.len() <= 8192 && !body.contains('\0'),
                "Enter a comment up to 8192 bytes."
            );
            Ok(Note {
                author: event.author.clone(),
                at: event.at,
                body: body.clone(),
            })
        };
        if let Change::Start(anchor, body) = &event.change {
            ensure!(event.thread == event.id, "Mismatched discussion ID.");
            anchor.validate()?;
            slots.insert(&event.thread, threads.len());
            threads.push(Thread {
                id: event.thread.clone(),
                anchor: anchor.clone(),
                notes: vec![note(body)?],
                resolved: false,
            });
            continue;
        }
        let thread = &mut threads[*slots
            .get(event.thread.as_str())
            .context("Missing original comment.")?];
        match &event.change {
            Change::Reply(body) => thread.notes.push(note(body)?),
            Change::Reattach(anchor) => {
                anchor.validate()?;
                thread.anchor = anchor.clone();
            }
            Change::Resolve(value) => thread.resolved = *value,
            Change::Start(..) => unreachable!(),
        }
    }
    threads.reverse();
    Ok(threads)
}

fn author(repo: &Repository) -> String {
    repo.config()
        .ok()
        .and_then(|c| c.get_string("user.name").ok())
        .filter(|s| !s.trim().is_empty() && !s.chars().any(char::is_control) && s.len() <= 256)
        .unwrap_or_else(|| "Author".into())
}

fn revision(repo: &Repository) -> Result<String> {
    Ok(repo
        .head()
        .and_then(|h| h.peel_to_commit())
        .context("Make an initial commit in this project to anchor discussions.")?
        .id()
        .to_string())
}

pub fn load(root: &Path) -> Result<Board> {
    let repo = repository(root)?;
    let tip = tip(&repo)?;
    Ok(Board {
        revision: revision(&repo)?,
        author: author(&repo),
        threads: threads(&read(&repo, tip)?)?,
        remote: Remote::configured(&repo).ok(),
        tip,
    })
}

fn advance(repo: &Repository, old: Option<Oid>, new: Oid) -> Result<()> {
    let update = if let Some(old) = old {
        repo.reference_matching(LOCAL, new, true, old, "Update Prism discussions")
    } else {
        repo.reference(LOCAL, new, false, "Start Prism discussions")
    };
    update.context("Discussions changed. Refresh and try again.")?;
    Ok(())
}

fn write(
    repo: &Repository,
    old: Option<Oid>,
    incoming: Option<Oid>,
    events: Vec<Event>,
) -> Result<()> {
    threads(&events)?;
    let data = serde_json::to_vec(&Log {
        schema: SCHEMA.into(),
        events,
    })?;
    ensure!(data.len() <= MAX_BYTES, "Discussion history exceeds 8 MiB.");
    let mut tree = repo.treebuilder(None)?;
    tree.insert(FILE, repo.blob(&data)?, 0o100644)?;
    let tree = repo.find_tree(tree.write()?)?;
    let signature = Signature::now("Prism discussions", "comments@prism.invalid")?;
    let parents = old
        .into_iter()
        .chain(incoming)
        .map(|id| repo.find_commit(id))
        .collect::<Result<Vec<_>, _>>()?;
    let commit = repo.commit(
        None,
        &signature,
        &signature,
        "Update manuscript discussions",
        &tree,
        &parents.iter().collect::<Vec<_>>(),
    )?;
    advance(repo, old, commit)
}

pub fn record(
    root: &Path,
    expected: Option<Oid>,
    thread: Option<&str>,
    change: Change,
) -> Result<String> {
    let repo = repository(root)?;
    let old = tip(&repo)?;
    ensure!(
        expected == old,
        "Discussions changed. Refresh before posting."
    );
    if let Change::Start(a, _) | Change::Reattach(a) = &change {
        ensure!(
            a.revision == revision(&repo)?,
            "The Git revision changed. Refresh and reselect the passage."
        );
        crate::project::project_path(root, &a.path)?;
    }
    let mut events = read(&repo, old)?;
    let id = Uuid::new_v4().to_string();
    let thread = thread.unwrap_or(&id).to_owned();
    events.push(Event {
        id,
        sequence: events.last().map_or(1, |e| e.sequence + 1),
        thread: thread.clone(),
        at: chrono::Utc::now().timestamp(),
        author: author(&repo),
        change,
    });
    write(&repo, old, None, events)?;
    Ok(thread)
}

// Every ancestor must be a discussion-only commit. A ref pointing at a
// manuscript commit must never turn publication into a push of project files.
fn check_history(repo: &Repository, head: Oid) -> Result<()> {
    let mut walk = repo.revwalk()?;
    walk.push(head)?;
    for (i, id) in walk.enumerate() {
        ensure!(i < MAX_EVENTS * 2, "Discussion branch is too large.");
        contents(repo, id?)?;
    }
    Ok(())
}

pub fn publish(root: &Path, remote: &Remote, expected: Oid) -> Result<()> {
    let repo = repository(root)?;
    ensure!(
        &Remote::configured(&repo)? == remote && tip(&repo)? == Some(expected),
        "Discussion target changed. Confirm publication again."
    );
    check_history(&repo, expected)?;
    read(&repo, Some(expected))?;
    remote.push(root, expected, PUBLISHED)
}

pub fn fetch(root: &Path, remote: &Remote) -> Result<()> {
    let repo = repository(root)?;
    ensure!(
        &Remote::configured(&repo)? == remote,
        "Remote changed. Refresh and check the destination."
    );
    let fetched = format!("refs/prism/remotes/{}/comments", remote.name);
    remote.fetch(root, PUBLISHED, &fetched)?;
    let incoming = repo.refname_to_id(&fetched)?;
    check_history(&repo, incoming)?;
    let received = read(&repo, Some(incoming))?;
    let old = tip(&repo)?;
    let Some(local) = old else {
        return advance(&repo, None, incoming);
    };
    let local_events = read(&repo, old)?;
    let mut all = BTreeMap::new();
    for event in local_events.iter().chain(&received) {
        if let Some(previous) = all.insert(event.id.clone(), event)
            && previous != event
        {
            bail!("Conflicting discussion IDs. No local discussion was replaced.");
        }
    }
    if incoming == local
        || (repo.graph_descendant_of(local, incoming)? && all.len() == local_events.len())
    {
        return Ok(());
    }
    if repo.graph_descendant_of(incoming, local)? && all.len() == received.len() {
        return advance(&repo, old, incoming);
    }
    let mut events = all.into_values().cloned().collect::<Vec<_>>();
    events.sort_by(|a, b| (a.sequence, &a.id).cmp(&(b.sequence, &b.id)));
    write(&repo, old, Some(incoming), events)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vcs::fixture::pair;
    use std::fs;

    fn selection(root: &Path) -> Result<Anchor> {
        let source = fs::read_to_string(root.join("main.tex"))?;
        Anchor::new(&load(root)?.revision, "main.tex", &source, 11..26)
    }
    #[test]
    fn context_follows_insertions_and_handles_ambiguity_and_unicode() -> Result<()> {
        let one = "α\nNhận xét.\nEnd\n";
        let start = one.find("Nhận").unwrap();
        let anchor = Anchor::new(
            &"1".repeat(40),
            "chapters/main.tex",
            one,
            start..start + "Nhận xét.".len(),
        )?;
        let new = format!("new line\n{one}");
        assert_eq!(&new[anchor.locate(&new).unwrap()], "Nhận xét.");
        assert!(anchor.locate(&format!("{one}{one}")).is_none());
        assert!(anchor.locate("Removed.").is_none());
        let repeated = "abc abc";
        let a = Anchor::new(&"1".repeat(40), "main.tex", repeated, 4..7)?;
        assert_eq!(a.locate(repeated), Some(4..7));
        assert!(Anchor::new(&"1".repeat(40), "../private.tex", one, 1..2).is_err());
        Ok(())
    }

    #[test]
    fn discussions_survive_reopen_and_leave_index_buffers_and_history_alone() -> Result<()> {
        let (_dir, root, _, bare) = pair()?;
        let anchor = selection(&root)?;
        assert_eq!(anchor.quote, "Selected claim.");
        let repo = repository(&root)?;
        let head = repo.head()?.target();
        fs::write(root.join("chapter.tex"), "Staged only\n")?;
        let mut index = repo.index()?;
        index.add_path(Path::new("chapter.tex"))?;
        index.write()?;
        fs::write(root.join("chapter.tex"), "More edits\n")?;
        let index_bytes = fs::read(repo.path().join("index"))?;
        let private = root.join(".prism/history.git");
        fs::create_dir_all(&private)?;
        fs::write(private.join("local"), "private history")?;
        let id = record(
            &root,
            None,
            None,
            Change::Start(anchor, "Please qualify this.".into()),
        )?;
        assert!(
            Repository::open_bare(&bare)?
                .find_reference(PUBLISHED)
                .is_err()
        );
        let first = load(&root)?;
        assert_eq!(first.threads[0].id, id);
        assert_eq!(first.threads[0].notes[0].body, "Please qualify this.");
        let file = root.join("main.tex");
        fs::write(
            &file,
            "Added above.\nFirst line\nSelected claim.\nLast line\n",
        )?;
        let new = fs::read_to_string(&file)?;
        let range = load(&root)?.threads[0].anchor.locate(&new).unwrap();
        assert_eq!(&new[range], "Selected claim.");
        fs::write(&file, "Rewritten.\n")?;
        assert!(
            load(&root)?.threads[0]
                .anchor
                .locate("Rewritten.\n")
                .is_none()
        );
        let next = Anchor::new(&first.revision, "main.tex", "Rewritten.\n", 0..10)?;
        record(&root, first.tip, Some(&id), Change::Reattach(next))?;
        assert!(record(&root, first.tip, Some(&id), Change::Resolve(true)).is_err());
        for resolved in [true, false] {
            let board = load(&root)?;
            record(&root, board.tip, Some(&id), Change::Resolve(resolved))?;
            assert_eq!(load(&root)?.threads[0].resolved, resolved);
        }
        assert_eq!(load(&root)?.threads[0].anchor.quote, "Rewritten.");
        assert_eq!(fs::read_to_string(&file)?, "Rewritten.\n");
        assert_eq!(
            fs::read_to_string(root.join("chapter.tex"))?,
            "More edits\n"
        );
        assert_eq!(fs::read(repo.path().join("index"))?, index_bytes);
        assert_eq!(repo.head()?.target(), head);
        assert_eq!(
            fs::read_to_string(private.join("local"))?,
            "private history"
        );
        Ok(())
    }

    #[test]
    fn explicit_git_exchange_merges_divergent_replies_without_sharing_project_objects() -> Result<()>
    {
        let (_dir, left, right, bare) = pair()?;
        let a = load(&left)?.remote.unwrap();
        let b = load(&right)?.remote.unwrap();
        let id = record(
            &left,
            None,
            None,
            Change::Start(selection(&left)?, "Discuss.".into()),
        )?;
        assert!(load(&right)?.threads.is_empty());
        publish(&left, &a, load(&left)?.tip.unwrap())?;
        fetch(&right, &b)?;
        let imported = load(&right)?;
        assert_eq!(imported.threads[0].id, id);
        record(
            &right,
            imported.tip,
            Some(&id),
            Change::Reply("Right note".into()),
        )?;
        record(
            &left,
            load(&left)?.tip,
            Some(&id),
            Change::Reply("Left note".into()),
        )?;
        publish(&left, &a, load(&left)?.tip.unwrap())?;
        assert!(publish(&right, &b, load(&right)?.tip.unwrap()).is_err());
        fetch(&right, &b)?;
        record(&right, load(&right)?.tip, Some(&id), Change::Resolve(true))?;
        publish(&right, &b, load(&right)?.tip.unwrap())?;
        fetch(&left, &a)?;
        let final_board = load(&left)?;
        let thread = &final_board.threads[0];
        assert!(thread.resolved);
        assert_eq!(thread.notes.len(), 3);
        for body in ["Right note", "Left note"] {
            assert!(thread.notes.iter().any(|n| n.body == body));
        }
        let repo = Repository::open_bare(&bare)?;
        let tip = repo.refname_to_id(PUBLISHED)?;
        check_history(&repo, tip)?;
        let mut walk = repo.revwalk()?;
        walk.push(tip)?;
        for id in walk {
            let entry = repo.find_commit(id?)?;
            assert_eq!(entry.tree()?.len(), 1);
            let file = repo.find_blob(contents(&repo, entry.id())?)?;
            let data = std::str::from_utf8(file.content())?;
            assert!(
                !data.contains("First line")
                    && !data.contains("Last line")
                    && !data.contains(".prism")
            );
        }
        assert_eq!(
            repo.refname_to_id("refs/heads/main")?.to_string(),
            final_board.revision
        );
        assert!(!repo.graph_descendant_of(tip, repo.refname_to_id("refs/heads/main")?)?);
        Ok(())
    }

    #[test]
    fn no_parent_discovery_or_private_history_and_no_foreign_ref_publication() -> Result<()> {
        let (_dir, left, _, bare) = pair()?;
        let chapter = left.join("subfolder");
        fs::create_dir(&chapter)?;
        assert!(load(&chapter).is_err());
        let repo = repository(&left)?;
        let remote = Remote::configured(&repo)?;
        let main = repo.refname_to_id("refs/heads/main")?;
        repo.reference(LOCAL, main, false, "test foreign ref")?;
        assert!(publish(&left, &remote, main).is_err());
        assert!(
            Repository::open_bare(bare)?
                .find_reference(PUBLISHED)
                .is_err()
        );
        Ok(())
    }
}
