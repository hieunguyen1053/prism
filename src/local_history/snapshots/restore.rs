use super::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub path: String,
    before: Option<String>,
    after: Option<String>,
}

impl Change {
    pub fn action(&self) -> &'static str {
        match (&self.before, &self.after) {
            (None, _) => "Restore",
            (_, None) => "Remove",
            _ => "Update",
        }
    }

    fn reverse(&self) -> Self {
        Self {
            path: self.path.clone(),
            before: self.after.clone(),
            after: self.before.clone(),
        }
    }

    fn verify(&self, root: &Path) -> Result<PathBuf> {
        let path = project::project_path(root, &self.path)?;
        let matched = match &self.before {
            Some(hash) => {
                path.is_file()
                    && path.metadata()?.len() <= MAX_ASSET
                    && digest(&fs::read(&path)?) == *hash
            }
            None => !path.try_exists()?,
        };
        ensure!(
            matched,
            "{} changed since preview. Review again.",
            self.path
        );
        Ok(path)
    }

    fn write(&self, root: &Path, db: &Connection) -> Result<()> {
        let data = self
            .after
            .as_deref()
            .map(|hash| object(db, hash))
            .transpose()?;
        let path = self.verify(root)?;
        match data {
            None => fs::remove_file(path)?,
            Some(data) if self.before.is_none() => project::persist_import(&path, data.as_slice())?,
            Some(data) => project::atomic_write(&path, &data)?,
        }
        Ok(())
    }
}

#[derive(Clone)]
pub struct Plan {
    pub changes: Vec<Change>,
    before: Files,
    after: Files,
    settings: Options,
}

impl Plan {
    pub fn removed(&self) -> Vec<String> {
        self.changes
            .iter()
            .filter(|c| c.after.is_none())
            .map(|c| c.path.clone())
            .collect()
    }

    pub fn reverse(&self) -> Self {
        Self {
            changes: self.changes.iter().rev().map(Change::reverse).collect(),
            before: self.after.clone(),
            after: self.before.clone(),
            settings: self.settings.clone(),
        }
    }
}

impl Archive {
    pub fn prepare_project_restore(
        &self,
        options: &Options,
        target: &Version,
        only: Option<&str>,
    ) -> Result<Plan> {
        let _lock = self.lock()?;
        let mut db = self.snapshot_db()?;
        let tx = db.transaction()?;
        let current = self.scan_version(&tx, options, "Before restore", now(), false)?;
        let previous_rules = Options {
            exclude: target.exclusions.clone(),
            ..Default::default()
        }
        .exclusions()?;
        let rules = options.exclusions()?;
        let mut after = current.files.clone();
        let mut changes = vec![];
        for path in paths(&current.files, &target.files) {
            // Restoring a removed TeX source reclassifies a same-stem
            // PDF as build output. Leave the output on disk and account for
            // the change in classification in the final verification.
            if Kind::from_name(&path) == Some(Kind::Pdf)
                && !target.files.contains_key(&path)
                && ["tex", "ltx", "TEX", "LTX"].iter().any(|ext| {
                    let source =
                        relative(Path::new(&path).with_extension(ext).to_str().unwrap_or(""));
                    target.files.contains_key(&source)
                        && only.is_none_or(|selected| selected == source)
                        && !excluded(&rules, &source)
                        && !excluded(&previous_rules, &source)
                })
            {
                after.remove(&path);
                continue;
            }
            if only.is_some_and(|selected| selected != path)
                || target.skipped.contains(&path)
                || excluded(&previous_rules, &path)
                || excluded(&rules, &path)
            {
                continue;
            }
            let before = current.files.get(&path).cloned();
            let next = target.files.get(&path).cloned();
            if before == next {
                continue;
            }
            ensure!(
                !current.skipped.contains(&path) && input_file(&self.root, &path),
                "Cannot safely restore {path}. Check local history exclusions and file size."
            );
            if let Some(hash) = &next {
                let bytes = object(&tx, hash)?;
                ensure!(
                    binary_asset(&path) || bytes.len() <= options.max_bytes(),
                    "Increase the Local History file size limit to restore {path}."
                );
                after.insert(path.clone(), hash.clone());
            } else {
                after.remove(&path);
            }
            let change = Change {
                path,
                before,
                after: next,
            };
            change.verify(&self.root)?;
            changes.push(change);
        }
        ensure!(!changes.is_empty(), "No changes to restore.");
        Ok(Plan {
            changes,
            before: current.files,
            after,
            settings: options.clone(),
        })
    }

    pub fn restore_project(&self, options: &Options, plan: &Plan) -> Result<()> {
        ensure!(
            &plan.settings == options,
            "History settings changed. Review again."
        );
        let _lock = self.lock()?;
        let mut db = self.snapshot_db()?;
        let tx = db.transaction()?;
        let current = self.scan_version(&tx, options, "Before restore", now(), false)?;
        ensure!(
            current.files == plan.before,
            "Project changed since preview. Review again."
        );
        for c in &plan.changes {
            c.verify(&self.root)?;
            if let Some(hash) = &c.after {
                object(&tx, hash)?;
            }
            if let Some(hash) = &c.before {
                object(&tx, hash)?;
            }
        }
        // Commit the safety copy before touching the working tree. Don't prune
        // the target while saving this copy, even for a retention limit of one.
        add_version(&tx, &current, 0, usize::MAX)?;
        tx.commit()?;
        let mut written = 0;
        let apply = (|| -> Result<()> {
            for c in &plan.changes {
                c.write(&self.root, &db)?;
                written += 1;
            }
            let tx = db.transaction()?;
            let restored = self.scan_version(&tx, options, "Restored", now(), false)?;
            ensure!(
                restored.files == plan.after,
                "Project changed while restoring."
            );
            add_version(&tx, &restored, 0, options.max_entries)?;
            tx.commit()?;
            Ok(())
        })();
        if let Err(error) = apply {
            let mut failed = vec![];
            for c in plan.changes[..written].iter().rev() {
                if c.reverse().write(&self.root, &db).is_err() {
                    failed.push(c.path.clone());
                }
            }
            ensure!(
                failed.is_empty(),
                "{error:#}. Could not roll back {}. Recover from Before restore in History.",
                failed.join(", ")
            );
            return Err(error);
        }
        Ok(())
    }
}
