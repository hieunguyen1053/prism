//! One Git note per original manuscript commit. A note contains every event
//! for threads started at that commit, even when a passage is reattached.
//! The notes history can merge independently of the manuscript and index.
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

pub const NOTES: &str = "refs/notes/prism-comments";
// Read-only source for users who wrote comments before the Git Notes format.
const LEGACY: &str = "refs/prism/comments";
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
                && self
                    .revision
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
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
    pub previous: Option<Oid>,
}

fn tip(repo: &Repository) -> Result<Option<Oid>> {
    match repo.refname_to_id(NOTES) {
        Ok(id) => Ok(Some(id)),
        Err(e) if e.code() == ErrorCode::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

pub(super) fn is_discussion(repo: &Repository, id: Oid) -> Result<bool> {
    let Some(head) = tip(repo)? else {
        return Ok(false);
    };
    Ok(head == id || repo.graph_descendant_of(head, id)?)
}

// Accept Git's flat or fan-out layout. Only allow note blobs, never extra
// files, submodules, symlinks or a foreign tree grafted onto this ref.
fn contents(repo: &Repository, id: Oid) -> Result<BTreeMap<String, Oid>> {
    fn visit(
        repo: &Repository,
        tree: &git2::Tree<'_>,
        prefix: &str,
        out: &mut BTreeMap<String, Oid>,
        bytes: &mut usize,
    ) -> Result<()> {
        ensure!(
            !tree.is_empty() && tree.len() <= MAX_EVENTS,
            "Invalid Git notes tree."
        );
        for entry in tree {
            let name = entry.name().context("Invalid Git note name.")?;
            ensure!(
                name.bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()),
                "Unrecognized file in discussion notes."
            );
            let key = format!("{prefix}{name}");
            match entry.filemode() {
                0o040000 if name.len() == 2 && key.len() < 40 => {
                    visit(repo, &repo.find_tree(entry.id())?, &key, out, bytes)?;
                }
                0o100644 if key.len() == 40 => {
                    let (len, kind) = repo.odb()?.read_header(entry.id())?;
                    *bytes = bytes.saturating_add(len);
                    ensure!(
                        kind == git2::ObjectType::Blob
                            && *bytes <= MAX_BYTES
                            && out.len() < MAX_EVENTS
                            && out.insert(key, entry.id()).is_none(),
                        "Invalid or oversized discussion notes."
                    );
                }
                _ => bail!("Unrecognized Git notes layout."),
            }
        }
        Ok(())
    }
    let commit = repo.find_commit(id)?;
    ensure!(
        commit.parent_count() <= 2,
        "Unrecognized discussion history."
    );
    let mut notes = BTreeMap::new();
    visit(repo, &commit.tree()?, "", &mut notes, &mut 0)?;
    Ok(notes)
}

fn parse(repo: &Repository, revision: &str, oid: Oid) -> Result<Vec<Event>> {
    let blob = repo.find_blob(oid)?;
    let log: Log = serde_json::from_slice(blob.content()).context("Invalid discussion note.")?;
    ensure!(
        log.schema == SCHEMA && !log.events.is_empty(),
        "Unsupported discussion format."
    );
    for event in &log.events {
        if let Change::Start(anchor, _) = &event.change {
            ensure!(
                anchor.revision == revision,
                "Thread attached to the wrong Git commit."
            );
        }
    }
    threads(&log.events)?;
    Ok(log.events)
}

fn read(repo: &Repository, id: Option<Oid>) -> Result<Vec<Event>> {
    let Some(id) = id else { return Ok(vec![]) };
    let mut events = vec![];
    for (revision, oid) in contents(repo, id)? {
        events.extend(parse(repo, &revision, oid)?);
        ensure!(events.len() <= MAX_EVENTS, "Too many discussion events.");
    }
    events.sort_by(|a, b| (a.sequence, &a.id).cmp(&(b.sequence, &b.id)));
    threads(&events)?;
    Ok(events)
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
    let events = read(&repo, tip)?;
    let previous = repo.refname_to_id(LEGACY).ok().filter(|id| {
        let seen: HashSet<_> = events.iter().map(|e| &e.id).collect();
        previous_events(&repo, *id).is_ok_and(|prior| prior.iter().any(|e| !seen.contains(&e.id)))
    });
    Ok(Board {
        revision: revision(&repo)?,
        author: author(&repo),
        threads: threads(&events)?,
        remote: Remote::configured(&repo).ok(),
        tip,
        previous,
    })
}

fn previous_events(repo: &Repository, id: Oid) -> Result<Vec<Event>> {
    let tree = repo.find_commit(id)?.tree()?;
    let entry = tree
        .get_name("prism-comments.json")
        .context("Unknown discussion format.")?;
    ensure!(
        tree.len() == 1
            && entry.filemode() == 0o100644
            && repo.odb()?.read_header(entry.id())?.0 <= MAX_BYTES,
        "Invalid discussion history."
    );
    let data = repo.find_blob(entry.id())?;
    let log: Log = serde_json::from_slice(data.content())?;
    ensure!(log.schema == SCHEMA, "Unsupported discussion format.");
    threads(&log.events)?;
    Ok(log.events)
}

/// Import validated events on request. Never link the old history as a parent
/// of a notes commit or modify the original ref, working files or index.
pub fn import_previous(root: &Path, expected: Option<Oid>, previous: Oid) -> Result<()> {
    let repo = repository(root)?;
    ensure!(
        repo.refname_to_id(LEGACY)? == previous && tip(&repo)? == expected,
        "Discussions changed. Refresh before importing."
    );
    let current = read(&repo, expected)?;
    let prior = previous_events(&repo, previous)?;
    let events = merge_events(&current, &prior)?;
    if events.len() > current.len() {
        write(&repo, expected, None, events)?;
    }
    Ok(())
}

fn advance(repo: &Repository, old: Option<Oid>, new: Oid) -> Result<()> {
    let update = if let Some(old) = old {
        repo.reference_matching(NOTES, new, true, old, "Update Prism discussions")
    } else {
        repo.reference(NOTES, new, false, "Start Prism discussions")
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
    let mut origins = HashMap::new();
    let mut groups = BTreeMap::<String, Vec<Event>>::new();
    for event in events {
        if let Change::Start(anchor, _) = &event.change {
            origins.insert(event.thread.clone(), anchor.revision.clone());
        }
        let original = origins
            .get(&event.thread)
            .context("Missing discussion origin.")?;
        groups.entry(original.clone()).or_default().push(event);
    }
    // Build a complete notes tree and publish it with one compare-and-swap.
    // Repeated note() calls would expose partially merged threads to readers.
    let mut tree = repo.treebuilder(None)?;
    let mut bytes = 0;
    for (revision, events) in groups {
        let data = serde_json::to_vec(&Log {
            schema: SCHEMA.into(),
            events,
        })?;
        bytes += data.len();
        ensure!(bytes <= MAX_BYTES, "Discussion history exceeds 8 MiB.");
        tree.insert(revision, repo.blob(&data)?, 0o100644)?;
    }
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
    let mut seen = HashSet::new();
    for (i, id) in walk.enumerate() {
        ensure!(i < MAX_EVENTS * 2, "Discussion history is too large.");
        let id = id?;
        ensure!(
            !super::privacy::credential(repo.odb()?.read(id)?.data()),
            "Review possible credentials in discussion metadata before syncing."
        );
        for (revision, oid) in contents(repo, id)? {
            if seen.insert((revision.clone(), oid)) {
                ensure!(
                    !super::privacy::credential(repo.find_blob(oid)?.content()),
                    "Review possible credentials in Git Notes before syncing comments."
                );
                parse(repo, &revision, oid)?;
            }
        }
    }
    Ok(())
}

pub fn publish(
    root: &Path,
    remote: &Remote,
    expected: Oid,
    account: Option<&crate::github::Account>,
) -> Result<()> {
    let repo = repository(root)?;
    ensure!(
        &Remote::configured(&repo)? == remote && tip(&repo)? == Some(expected),
        "Discussion target changed. Confirm publication again."
    );
    check_history(&repo, expected)?;
    read(&repo, Some(expected))?;
    remote.push(root, expected, NOTES, account)
}

pub fn fetch(root: &Path, remote: &Remote, account: Option<&crate::github::Account>) -> Result<()> {
    let repo = repository(root)?;
    ensure!(
        &Remote::configured(&repo)? == remote,
        "Remote changed. Refresh and check the destination."
    );
    let fetched = format!("refs/notes/prism-incoming-{}", Uuid::new_v4());
    remote.fetch(root, NOTES, &fetched, account)?;
    let mut reference = repo.find_reference(&fetched)?;
    let incoming = reference.target().context("Invalid fetched notes.")?;
    // Keep the incoming objects rooted while validating and merging them.
    let result = merge(&repo, incoming);
    reference.delete()?;
    result
}

fn merge(repo: &Repository, incoming: Oid) -> Result<()> {
    check_history(repo, incoming)?;
    let received = read(repo, Some(incoming))?;
    let old = tip(repo)?;
    let Some(local) = old else {
        return advance(repo, None, incoming);
    };
    let local_events = read(repo, old)?;
    let all = merge_events(&local_events, &received)?;
    if incoming == local
        || (repo.graph_descendant_of(local, incoming)? && all.len() == local_events.len())
    {
        return Ok(());
    }
    if repo.graph_descendant_of(incoming, local)? && all.len() == received.len() {
        return advance(repo, old, incoming);
    }
    write(repo, old, Some(incoming), all)
}

fn merge_events(local: &[Event], incoming: &[Event]) -> Result<Vec<Event>> {
    let mut all = BTreeMap::new();
    for event in local.iter().chain(incoming) {
        if let Some(previous) = all.insert(&event.id, event)
            && previous != event
        {
            bail!("Conflicting discussion IDs. No local discussion was replaced.");
        }
    }
    let mut events = all.into_values().cloned().collect::<Vec<_>>();
    events.sort_by(|a, b| (a.sequence, &a.id).cmp(&(b.sequence, &b.id)));
    Ok(events)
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
        assert!(Repository::open_bare(&bare)?.find_reference(NOTES).is_err());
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
    fn earlier_comments_import_once_without_linking_the_old_history() -> Result<()> {
        let (_dir, root, _, bare) = pair()?;
        let repo = repository(&root)?;
        let head = repo.head()?.peel_to_commit()?;
        let index = fs::read(repo.path().join("index"))?;
        let id = Uuid::new_v4().to_string();
        let log = Log {
            schema: SCHEMA.into(),
            events: vec![
                Event {
                    id: id.clone(),
                    sequence: 1,
                    thread: id.clone(),
                    author: "Writer".into(),
                    at: 123,
                    change: Change::Start(selection(&root)?, "Earlier discussion".into()),
                },
                Event {
                    id: Uuid::new_v4().to_string(),
                    sequence: 2,
                    thread: id.clone(),
                    author: "Editor".into(),
                    at: 125,
                    change: Change::Reply("Reply".into()),
                },
            ],
        };
        let mut tree = repo.treebuilder(None)?;
        tree.insert(
            "prism-comments.json",
            repo.blob(&serde_json::to_vec(&log)?)?,
            0o100644,
        )?;
        let author = Signature::now("Writer", "writer@example.invalid")?;
        let previous = repo.commit(
            Some(LEGACY),
            &author,
            &author,
            "Previous discussions",
            &repo.find_tree(tree.write()?)?,
            &[],
        )?;
        let board = load(&root)?;
        assert_eq!(board.previous, Some(previous));
        assert!(board.tip.is_none() && board.threads.is_empty());
        record(
            &root,
            None,
            None,
            Change::Start(selection(&root)?, "New note".into()),
        )?;
        assert!(import_previous(&root, None, previous).is_err());
        import_previous(&root, tip(&repo)?, previous)?;
        let board = load(&root)?;
        assert_eq!(board.threads.len(), 2);
        assert!(board.previous.is_none());
        assert_eq!(
            board
                .threads
                .iter()
                .find(|t| t.id == id)
                .unwrap()
                .notes
                .len(),
            2
        );
        import_previous(&root, board.tip, previous)?;
        assert_eq!(board.tip, tip(&repo)?);
        assert_eq!(repo.refname_to_id(LEGACY)?, previous);
        assert_eq!(repo.head()?.target(), Some(head.id()));
        assert_eq!(fs::read(repo.path().join("index"))?, index);
        publish(
            &root,
            board.remote.as_ref().unwrap(),
            board.tip.unwrap(),
            None,
        )?;
        assert!(Repository::open_bare(bare)?.find_commit(previous).is_err());
        Ok(())
    }

    #[test]
    fn private_notes_stay_local_and_cannot_be_used_as_manuscript_baselines() -> Result<()> {
        use crate::vcs::changes;
        let (_dir, left, _, bare) = pair()?;
        let remote = load(&left)?.remote.unwrap();
        assert!(
            fetch(&left, &remote, None)
                .unwrap_err()
                .to_string()
                .contains("notes")
        );
        record(
            &left,
            None,
            None,
            Change::Start(
                selection(&left)?,
                "password = placeholder-secret-value".into(),
            ),
        )?;
        let note = load(&left)?.tip.unwrap();
        for name in [NOTES.to_string(), note.to_string()] {
            assert!(changes::scan(&left, &name, &Default::default()).is_err());
        }
        assert!(
            publish(&left, &remote, note, None)
                .unwrap_err()
                .to_string()
                .contains("credential")
        );
        assert!(Repository::open_bare(&bare)?.find_reference(NOTES).is_err());
        assert!(
            repository(&left)?
                .references_glob("refs/notes/prism-incoming-*")?
                .next()
                .is_none()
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
        publish(&left, &a, load(&left)?.tip.unwrap(), None)?;
        fetch(&right, &b, None)?;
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
        publish(&left, &a, load(&left)?.tip.unwrap(), None)?;
        assert!(publish(&right, &b, load(&right)?.tip.unwrap(), None).is_err());
        fetch(&right, &b, None)?;
        record(&right, load(&right)?.tip, Some(&id), Change::Resolve(true))?;
        publish(&right, &b, load(&right)?.tip.unwrap(), None)?;
        fetch(&left, &a, None)?;
        let final_board = load(&left)?;
        let thread = &final_board.threads[0];
        assert!(thread.resolved);
        assert_eq!(thread.notes.len(), 3);
        for body in ["Right note", "Left note"] {
            assert!(thread.notes.iter().any(|n| n.body == body));
        }
        let repo = Repository::open_bare(&bare)?;
        let tip = repo.refname_to_id(NOTES)?;
        check_history(&repo, tip)?;
        let mut walk = repo.revwalk()?;
        walk.push(tip)?;
        for id in walk {
            let entry = repo.find_commit(id?)?;
            assert_eq!(entry.tree()?.len(), 1);
            let file = repo.find_blob(contents(&repo, entry.id())?[&final_board.revision])?;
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
        repo.reference(NOTES, main, false, "test foreign ref")?;
        assert!(publish(&left, &remote, main, None).is_err());
        assert!(Repository::open_bare(bare)?.find_reference(NOTES).is_err());
        Ok(())
    }
}
