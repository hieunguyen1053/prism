use super::*;
use std::io::{Read, Seek};

const BUFFER_LIMIT: usize = 2 * 1024 * 1024;

/// A folder can contain thousands of manuscripts. Spill larger batches to an
/// anonymous file in the private history folder until Trash confirms success.
pub struct Deletion {
    archive: Archive,
    options: Options,
    files: Vec<(String, usize)>,
    data: tempfile::SpooledTempFile,
    when: i64,
}

impl Archive {
    pub fn capture_deletion(
        &self,
        options: &Options,
        path: &str,
        files: &[project::Entry],
    ) -> Result<Option<Deletion>> {
        if !options.enabled || options.max_entries == 0 {
            return Ok(None);
        }
        let rules = options.exclusions()?;
        let base = self.base()?;
        let mut data = tempfile::spooled_tempfile_in(BUFFER_LIMIT, &base);
        let mut selected = Vec::new();
        let mut text = String::new();
        for file in files {
            let rel = &file.rel;
            if !file.kind.is_text()
                || !Path::new(rel).starts_with(path)
                || !supported(rel)
                || excluded(&rules, rel)
            {
                continue;
            }
            let Ok(target) = project::project_path(&self.root, rel) else {
                continue;
            };
            let max = options.max_bytes() as u64;
            if !target
                .metadata()
                .is_ok_and(|m| m.is_file() && m.len() <= max)
            {
                continue;
            }
            let Ok(input) = fs::File::open(target) else {
                continue;
            };
            text.clear();
            if input
                .take(max.saturating_add(1))
                .read_to_string(&mut text)
                .is_err()
                || text.len() > options.max_bytes()
                || !safe_text(&text)
            {
                continue;
            }
            if selected.is_empty() {
                private_directory(&base)?;
            }
            data.write_all(text.as_bytes())?;
            selected.push((rel.clone(), text.len()));
        }
        Ok((!selected.is_empty()).then(|| Deletion {
            archive: self.clone(),
            options: options.clone(),
            files: selected,
            data,
            when: now(),
        }))
    }
}

impl Deletion {
    pub fn record(mut self) -> Result<()> {
        self.data.rewind()?;
        let mut bytes = Vec::new();
        let mut result = Ok(());
        for (rel, len) in self.files {
            bytes.resize(len, 0);
            self.data.read_exact(&mut bytes)?;
            // A corrupt entry for one file must not prevent the others being saved.
            let saved = self.archive.record(
                &self.options,
                &rel,
                Some(std::str::from_utf8(&bytes)?),
                None,
                Source::Deleted,
                self.when,
            );
            result = result.and(saved);
        }
        result
    }
}

#[cfg(test)]
#[test]
fn a_large_folder_only_enters_history_after_successful_deletion() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("project");
    fs::create_dir_all(root.join("papers"))?;
    let archive = Archive {
        root: root.clone(),
        home: Some(dir.path().join(".prism")),
    };
    let options = Options {
        exclude: "papers/excluded.tex".into(),
        ..Default::default()
    };
    let page = "Đ".repeat(options.max_bytes() / 2);
    let count = BUFFER_LIMIT / page.len() + 1;
    for n in 0..count {
        fs::write(root.join(format!("papers/{n}.tex")), &page)?;
    }
    fs::write(root.join("papers/empty.tex"), "")?;
    fs::write(root.join("papers/excluded.tex"), "excluded")?;
    fs::write(
        root.join("papers/private.tex"),
        "password = abcdefghijklmnop",
    )?;
    fs::write(root.join("papers/binary.tex"), b"a\0b")?;
    fs::write(root.join("papers.tex"), "sibling")?;
    let files = project::scan(&root)?;
    let capture = || archive.capture_deletion(&options, "papers", &files);
    let batch = capture()?.unwrap();
    assert!(batch.data.is_rolled());
    drop(batch);
    assert!(archive.files()?.is_empty());
    assert!(fs::read_dir(archive.base()?)?.next().is_none());
    let batch = capture()?.unwrap();
    fs::rename(root.join("papers"), dir.path().join("trash"))?;
    batch.record()?;
    assert_eq!(archive.files()?.len(), count + 1);
    for n in 0..count {
        let path = format!("papers/{n}.tex");
        let rows = archive.list(&path)?;
        assert_eq!(rows[0].source, Source::Deleted);
        assert_eq!(archive.content(&path, &rows[0].id)?, page);
    }
    let empty = archive.list("papers/empty.tex")?;
    assert_eq!(archive.content("papers/empty.tex", &empty[0].id)?, "");
    Ok(())
}
