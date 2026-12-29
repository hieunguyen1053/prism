//! The model supplies only library and item identifiers. Prism chooses the
//! destination and builds the proposal from Zotero's own BibTeX.
use super::*;
use crate::{
    bibliography as bib, references,
    zotero::{Client, Library, Scope},
};

impl Worker {
    fn zotero_scope(&self) -> Result<&Scope> {
        self.check()?;
        let scope = self
            .turn
            .zotero
            .as_ref()
            .context("Zotero access is off for this project.")?;
        ensure!(
            self.turn
                .settings
                .zotero_user
                .as_ref()
                .is_some_and(|(id, _)| *id == scope.owner)
                && !scope.libraries.is_empty(),
            "Zotero account or library selection changed."
        );
        Ok(scope)
    }

    fn permitted_library(&self, id: &str) -> Result<&Library> {
        self.zotero_scope()?
            .libraries
            .iter()
            .find(|l| l.id == id)
            .context("This library is outside the project's selected Zotero libraries.")
    }

    pub(super) fn zotero_search(&self, args: &tools::ZoteroSearch) -> Result<String> {
        let scope = self.zotero_scope()?;
        let libraries = match &args.library_id {
            Some(id) => std::slice::from_ref(self.permitted_library(id)?),
            None => scope.libraries.as_slice(),
        };
        let limit = args.limit.unwrap_or(10).clamp(1, 30);
        let client = Client::new(&scope.owner)?;
        let mut hits = vec![];
        for library in libraries {
            self.check()?;
            for paper in client.search(library, &args.query, limit - hits.len())? {
                hits.push(json!({
                    "library_id":library.id, "library":library.name, "item_key":paper.item_key,
                    "title":paper.title, "authors":paper.authors, "date":paper.date,
                    "doi":paper.doi, "publication":paper.publication
                }));
                if hits.len() == limit {
                    break;
                }
            }
            if hits.len() == limit {
                break;
            }
        }
        self.check()?;
        Ok(actions::shortened(serde_json::to_string(&hits)?))
    }

    pub(super) fn zotero_item(&self, args: &tools::ZoteroGetItem) -> Result<String> {
        let library = self.permitted_library(&args.library_id)?;
        let paper = Client::new(&self.zotero_scope()?.owner)?.item(library, &args.item_key)?;
        self.check()?;
        Ok(actions::shortened(serde_json::to_string(&paper)?))
    }

    pub(super) fn zotero_import(&self, args: &tools::ZoteroImport) -> Result<String> {
        let library = self.permitted_library(&args.library_id)?;
        ensure!(
            self.turn.permission_mode != PermissionMode::ReadOnly,
            "Read only mode"
        );
        let paper = Client::new(&self.zotero_scope()?.owner)?.item(library, &args.item_key)?;
        self.check()?;
        let record = paper.record(library).context("Missing BibTeX entry")?;
        self.propose_reference(&record)
    }

    fn propose_reference(&self, entry: &bib::Record) -> Result<String> {
        let root = &self.turn.root;
        let project = references::Project {
            root: root.clone(),
            active: self.turn.active.clone(),
            selected: self.turn.compiler.main.clone(),
            files: project::scan(root)?,
            buffers: Default::default(),
        };
        let files = bib::files(root, &project.files, Default::default())?;
        if let Some(found) = bib::existing(&bib::catalog(&files), entry)? {
            return Ok(format!(
                "Already in {}. Cite the existing key {}.",
                found.origin, found.key
            ));
        }
        let declared = references::health::declared(&project);
        let path = bib::destinations(
            &files,
            &self.turn.links,
            self.turn.main_bib.as_deref(),
            &declared,
        )
        .remove(0);
        actions::writable(&path)?;
        self.turn.links.writable(root, &path)?;
        bib::validate_import(&files, &path, entry, &files)?;
        let before = files.get(&path).cloned();
        let after = bib::append(before.as_deref().unwrap_or(""), entry);
        ensure!(
            !after.contains('\0') && after.len() as u64 <= edit::MAX_TEXT,
            "Invalid bibliography or over 4 MB"
        );
        let mut detail = format!("Added citation key {}. ", entry.key);
        if !declared.contains(&path) {
            detail.push_str("The manuscript may need a bibliography declaration for this file. ");
        }
        self.submit_proposal(
            Proposal {
                path,
                tool: "ZoteroImport".into(),
                before,
                after,
            },
            detail,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::review::Review;
    use std::fs;
    #[test]
    fn zotero_restricted_dispatch_and_tool_publication() -> Result<()> {
        use PermissionMode::*;
        let names = |mode, allowed: &[String], grant| {
            tools::list(allowed, true, false, mode, grant, true)
                .into_iter()
                .filter_map(|v| {
                    v["name"]
                        .as_str()
                        .filter(|name| name.starts_with("Zotero"))
                        .map(String::from)
                })
                .collect::<Vec<_>>()
        };
        assert!(names(FullAccess, &[], false).is_empty());
        assert_eq!(
            names(ReadOnly, &[], true),
            ["ZoteroSearch", "ZoteroGetItem"]
        );
        assert_eq!(
            names(AskForApproval, &[], true),
            ["ZoteroSearch", "ZoteroGetItem", "ZoteroImport"]
        );
        assert_eq!(
            names(FullAccess, &["ZoteroSearch".into()], true),
            ["ZoteroSearch"]
        );
        let tmp = tempfile::tempdir()?;
        let mut turn =
            crate::agent::tests::new_turn(tmp.path(), "http://localhost:1/v1", "test", true);
        turn.settings.zotero_user = Some(("42".into(), "test".into()));
        let (sender, _rx) = async_channel::unbounded();
        let mut worker = Worker {
            job: Arc::default(),
            sender,
            turn,
        };
        let args = r#"{"library_id":"group:42","item_key":"ABC"}"#;
        let search = Tool::parse(
            "ZoteroSearch",
            r#"{"query":"AI","library_id":"group:42"}"#,
            &[],
        )?;
        let read = Tool::parse("ZoteroGetItem", args, &[])?;
        let import = Tool::parse("ZoteroImport", args, &[])?;
        assert!(!import.allowed_in(ReadOnly));
        assert!(Tool::parse("ZoteroImport", args, &["Read".into()]).is_err());
        for tool in [&search, &read, &import] {
            assert!(
                worker
                    .invoke(tool)
                    .unwrap_err()
                    .to_string()
                    .contains("off for this project")
            );
        }
        worker.turn.zotero = Some(Scope {
            owner: "42".into(),
            libraries: vec![Library::personal("42")],
        });
        for tool in [&search, &read, &import] {
            assert!(
                worker
                    .invoke(tool)
                    .unwrap_err()
                    .to_string()
                    .contains("outside")
            );
        }
        worker.turn.settings.zotero_user = None;
        assert!(worker.zotero_scope().is_err());
        Ok(())
    }

    #[test]
    fn linked_zotero_bibliography_blocks_ordinary_agent_edits() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let mut turn =
            crate::agent::tests::new_turn(tmp.path(), "http://localhost:1/v1", "test", true);
        turn.permission_mode = PermissionMode::FullAccess;
        let text = "@book{key,title={Original}}";
        fs::write(tmp.path().join("refs.bib"), text)?;
        turn.links.0.insert(
            "refs.bib".into(),
            crate::zotero::Link::new("42".into(), Library::personal("42"), text),
        );
        let (sender, events) = async_channel::unbounded();
        let worker = Worker {
            job: Arc::default(),
            sender,
            turn,
        };
        for (tool, args) in [
            (
                "Write",
                r#"{"file_path":"refs.bib","content":"Replacement"}"#,
            ),
            (
                "Edit",
                r#"{"file_path":"refs.bib","old_string":"Original","new_string":"Replacement","replace_all":false}"#,
            ),
        ] {
            let error = worker.invoke(&Tool::parse(tool, args, &[])?).unwrap_err();
            assert!(error.to_string().contains("Zotero"), "{error}");
        }
        assert!(events.is_empty());
        assert_eq!(fs::read_to_string(tmp.path().join("refs.bib"))?, text);
        Ok(())
    }

    #[test]
    fn zotero_import_requires_exact_preview_even_with_full_access() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        fs::write(
            root.join("main.tex"),
            r"\documentclass{article}\bibliography{z}",
        )?;
        fs::write(root.join("a.bib"), "% unrelated")?;
        fs::write(root.join("z.bib"), "% existing\n")?;
        let paper = bib::records(
            "My Library",
            "@book{key,title={Example},doi={10.1000/abc}}",
            true,
        )
        .remove(0);
        for approve in [false, true] {
            let mut turn =
                crate::agent::tests::new_turn(root, "http://localhost:1/v1", "test", true);
            turn.permission_mode = PermissionMode::FullAccess;
            let (sender, events) = async_channel::unbounded();
            let worker = Worker {
                job: Arc::default(),
                sender,
                turn,
            };
            let record = paper.clone();
            let job = std::thread::spawn(move || worker.propose_reference(&record));
            let Event::Approval(request) = events.recv_blocking()? else {
                bail!("Missing approval")
            };
            let ApprovalAction::Edit(preview) = request.action else {
                bail!("Missing diff")
            };
            assert_eq!(preview.path, "z.bib");
            assert_eq!(fs::read_to_string(root.join("z.bib"))?, "% existing\n");
            request.reply.send(approve).unwrap();
            if approve {
                let Event::Change(change, shown, reply) = events.recv_blocking()? else {
                    bail!("Missing change")
                };
                assert!(Arc::ptr_eq(&shown, &preview));
                assert_eq!(change.tool, "ZoteroImport");
                let mut files = bib::files(root, &project::scan(root)?, Default::default())?;
                bib::verify_proposal(&files, &change)?;
                files.insert(
                    "other.bib".into(),
                    "@book{different,doi={10.1000/ABC}}".into(),
                );
                assert!(bib::verify_proposal(&files, &change).is_err());
                let mut review = Review::default();
                review.apply(root, change)?;
                reply.send(Ok(())).unwrap();
                assert!(job.join().unwrap()?.contains("citation key key"));
            } else {
                assert!(
                    job.join()
                        .unwrap()
                        .unwrap_err()
                        .to_string()
                        .contains("declined")
                );
                assert_eq!(fs::read_to_string(root.join("z.bib"))?, "% existing\n");
            }
        }
        assert_eq!(
            fs::read_to_string(root.join("z.bib"))?
                .matches("@book")
                .count(),
            1
        );
        Ok(())
    }
}
