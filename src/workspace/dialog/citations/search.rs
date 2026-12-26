use super::*;
use std::collections::HashMap;

struct Remote {
    library: String,
    item: String,
    entry: Arc<Record>,
}

impl Remote {
    fn new(library: &zotero::Library, item: String, entry: Record) -> Self {
        Self {
            library: library.id.clone(),
            item,
            entry: Arc::new(entry),
        }
    }
}

#[derive(Default)]
struct Local {
    entries: Vec<Arc<Record>>,
    keys: HashMap<String, usize>,
    dois: HashMap<String, usize>,
}

impl Local {
    fn index(entries: Vec<Record>) -> Self {
        let mut local = Self::default();
        for entry in entries {
            let i = local.entries.len();
            local.keys.entry(entry.key.clone()).or_insert(i);
            if let Some(doi) = &entry.doi {
                local.dois.entry(doi.clone()).or_insert(i);
            }
            local.entries.push(Arc::new(entry));
        }
        local
    }
    fn matching(&self, entry: &Record) -> Option<&Arc<Record>> {
        let i = entry
            .doi
            .as_ref()
            .and_then(|doi| self.dois.get(doi))
            .or_else(|| self.keys.get(&entry.key))?;
        let local = &self.entries[*i];
        local.same_paper(entry).then_some(local)
    }
}

/// Parse and index once per picker. Scrolling and cursor redraws only read
/// the visible hits, even for a large linked bibliography.
#[derive(Default)]
pub(super) struct Results {
    local: Local,
    cached: Vec<Remote>,
    live: Vec<Remote>,
    hits: Vec<Arc<Record>>,
}

impl Results {
    fn remember(&mut self, library: &zotero::Library, papers: &[zotero::Paper]) {
        let fresh = papers.iter().filter_map(|paper| {
            Some(Remote::new(
                library,
                paper.item_key.clone(),
                paper.record(library)?,
            ))
        });
        self.live.extend(fresh);
        self.discard_stale();
    }
    fn discard_stale(&mut self) {
        self.cached.retain(|item| {
            !self
                .live
                .iter()
                .any(|hit| hit.library == item.library && hit.item == item.item)
        });
    }

    fn filter(&mut self, query: &str, simple: bool) {
        let query = query.trim().to_lowercase();
        self.hits.clear();
        self.hits.extend(
            self.local
                .entries
                .iter()
                .filter(|entry| {
                    if simple {
                        entry.key.to_lowercase().contains(&query)
                    } else {
                        entry.matches(&query)
                    }
                })
                .take(100)
                .cloned(),
        );
        if simple {
            return;
        }
        let mut seen = HashSet::new();
        let mut count = self.hits.len();
        for item in self
            .live
            .iter()
            .chain(self.cached.iter().filter(|item| item.entry.matches(&query)))
        {
            let entry = &item.entry;
            if !seen.insert((&entry.key, &entry.title, &entry.doi)) {
                continue;
            }
            if let Some(local) = self.local.matching(entry) {
                if !self.hits[..count].iter().any(|hit| Arc::ptr_eq(hit, local)) {
                    self.hits.insert(count, local.clone());
                    count += 1;
                }
            } else {
                self.hits.push(entry.clone());
            }
            if seen.len() >= 50 {
                break;
            }
        }
    }
}

impl Picker {
    pub(super) fn hits(&self) -> &[Arc<Record>] {
        &self.results.hits
    }

    fn filter(&mut self) {
        let selected = self.hits().get(self.selected).cloned();
        self.results.filter(&self.query, self.simple);
        self.selected = selected
            .and_then(|old| {
                self.hits().iter().position(|hit| {
                    Arc::ptr_eq(&old, hit)
                        || (hit.origin == old.origin && hit.key == old.key && hit.doi == old.doi)
                })
            })
            .unwrap_or(0);
    }
}

impl Workspace {
    pub(super) fn start_references(
        &mut self,
        target: Target,
        query: String,
        inline: bool,
        cx: &mut Context<Self>,
    ) {
        self.citations.clear();
        self.citations.target = Some(target);
        self.citations.inline = inline;
        self.citations.simple = self.reference_options.simple;
        let root = self.root.clone();
        let inventory = self.files.clone();
        let buffers = self.bib_buffers();
        let mut cached = Vec::new();
        if let Some(scope) = self.reference_options.scope(&self.settings, false) {
            for library in scope.libraries {
                let cache = zotero::Cache::load(&self.store, &root, &scope.owner, &library);
                cached.push((library, cache));
            }
        }
        self.citations.load = Some(cx.spawn(async move |view, cx| {
            let result = cx
                .background_spawn(async move {
                    let files = bib::files(&root, &inventory, buffers)?;
                    let entries = Local::index(bib::catalog(&files));
                    let cached: Vec<_> = cached
                        .into_iter()
                        .flat_map(|(lib, c)| {
                            c.records(&lib)
                                .into_iter()
                                .map(move |(key, record)| Remote::new(&lib, key, record))
                        })
                        .collect();
                    Ok::<_, anyhow::Error>((files, entries, cached))
                })
                .await;
            let _ = view.update(cx, |s, cx| {
                match result {
                    Ok((files, entries, cached)) => {
                        s.citations.results.local = entries;
                        s.citations.files = files;
                        s.citations.results.cached = cached;
                        s.citations.results.discard_stale();
                        s.citations.filter();
                    }
                    Err(e) => s.citations.message = tr!("citations.load", e = e),
                }
                s.citations.load = None;
                cx.notify();
            });
        }));
        self.search_references(query, cx);
    }

    pub(super) fn search_references(&mut self, query: String, cx: &mut Context<Self>) {
        let picker = &mut self.citations;
        picker.reset();
        picker.query = query.clone();
        picker.cancel.store(true, Ordering::Relaxed);
        picker.search = None;
        picker
            .results
            .cached
            .splice(..0, picker.results.live.drain(..));
        picker.results.filter(&query, picker.simple);
        picker.status.clear();
        picker.message.clear();
        let Some(scope) = self.reference_options.scope(&self.settings, false) else {
            return;
        };
        if query.trim().is_empty() {
            return;
        }
        picker.cancel = Default::default();
        let cancel = picker.cancel.clone();
        picker.status = tr!("zotero.searching").into();
        picker.search = Some(cx.spawn(async move |view, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(300))
                .await;
            let request = scope.clone();
            let stopped = cancel.clone();
            let result = cx
                .background_spawn(async move {
                    let api = zotero::Client::new(&request.owner)?;
                    let mut results = Vec::new();
                    for library in request.libraries {
                        ensure!(!stopped.load(Ordering::Relaxed), "Cancelled");
                        let result = api.search(&library, &query, 30);
                        results.push((library, result));
                    }
                    Ok::<_, anyhow::Error>(results)
                })
                .await;
            let _ = view.update(cx, |s, cx| {
                if cancel.load(Ordering::Relaxed)
                    || s.reference_options.scope(&s.settings, false).as_ref() != Some(&scope)
                {
                    return;
                }
                let mut failed = result.is_err();
                for (library, papers) in result.unwrap_or_default() {
                    let Ok(papers) = papers else {
                        failed = true;
                        continue;
                    };
                    let mut cache = zotero::Cache::load(&s.store, &s.root, &scope.owner, &library);
                    cache.update(&papers);
                    if let Err(e) = cache.save(&s.store, &s.root, &scope.owner, &library) {
                        s.citations.message = e.to_string();
                    }
                    s.citations.results.remember(&library, &papers);
                }
                s.citations.filter();
                s.citations.status = if failed {
                    tr!("zotero.offline").into()
                } else {
                    String::new()
                };
                cx.notify();
            });
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::{Local, Remote, Results, bib, zotero};

    fn item(library: &str, item: &str, text: &str) -> Remote {
        let group = zotero::Library {
            id: library.into(),
            name: library.into(),
        };
        Remote::new(
            &group,
            item.into(),
            bib::records(group.label(), text, true).remove(0),
        )
    }

    #[test]
    fn zotero_search_replaces_stale_items_and_prefers_project_doi() {
        let mut results = Results {
            local: Local::index(bib::records(
                "paper.bib",
                "@book{local, title={Original}, doi={10.1234/paper}}",
                false,
            )),
            cached: vec![
                item("user:1", "ABC", "@book{old, title={Previous}}"),
                item("group:1", "ABC", "@book{other, title={Other group}}"),
            ],
            live: vec![
                item(
                    "user:1",
                    "ABC",
                    "@book{new, title={New}, doi={10.1234/PAPER}}",
                ),
                item("group:1", "DEF", "@book{another, title={New edition}}"),
            ],
            hits: Vec::new(),
        };
        results.discard_stale();
        results.filter("new", false);
        assert_eq!(
            results
                .hits
                .iter()
                .map(|e| e.key.as_str())
                .collect::<Vec<_>>(),
            ["local", "another"]
        );
        assert!(!results.hits[0].zotero && results.hits[1].zotero);
        assert_eq!(results.cached.len(), 1);
        assert_eq!(results.cached[0].entry.key, "other");
        results.filter("original", true);
        assert!(results.hits.is_empty());
        results.filter("loc", true);
        assert_eq!(results.hits.len(), 1);
    }
}
