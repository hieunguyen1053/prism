use super::*;
use std::io;
use std::sync::Arc;
use tempfile::NamedTempFile;
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

/// Keep the exact bytes that were checked. Export never reconstructs a ZIP
/// from the (possibly changed) working tree.
pub struct Package {
    pub(super) zip: NamedTempFile,
    hash: [u8; 32],
    pub size: u64,
    pub report: PreflightReport,
    pub preview: Option<Arc<Vec<u8>>>,
    pub pages: usize,
}

fn transfer(mut input: impl Read, mut output: impl Write, cancel: &AtomicBool) -> Result<[u8; 32]> {
    let mut hash = Sha256::new();
    let mut buf = vec![0; 64 * 1024];
    loop {
        active(cancel)?;
        let len = input.read(&mut buf)?;
        if len == 0 {
            break;
        }
        hash.update(&buf[..len]);
        output.write_all(&buf[..len])?;
    }
    Ok(hash.finalize().into())
}

impl SubmissionManifest {
    fn pack(&self, selection: &Selection, cancel: &AtomicBool) -> Result<NamedTempFile> {
        ensure!(
            selection.iter().all(|&i| i < self.files.len())
                && selection
                    .iter()
                    .any(|&i| self.files[i].origin == Origin::Main),
            "{}",
            tr!("submit.no_main")
        );
        let mut zip = NamedTempFile::new()?;
        let mut writer = ZipWriter::new(zip.as_file_mut());
        for &index in selection {
            let file = &self.files[index];
            let source = project::project_path(self.snapshot.path(), &file.path)?;
            ensure!(safe_path(&file.path), "{}", tr!("submit.private"));
            writer.start_file(&file.path, SimpleFileOptions::default())?;
            let hash = transfer(fs::File::open(source)?, &mut writer, cancel)?;
            ensure!(hash == file.hash, "{}", tr!("submit.changed"));
        }
        writer.finish()?;
        Ok(zip)
    }

    // Only accept the exact, ordered entries that the author reviewed. Use
    // their known relative paths and byte limits, never paths from an archive.
    fn unpack(
        &self,
        zip: &NamedTempFile,
        selection: &Selection,
        cancel: &AtomicBool,
    ) -> Result<TempDir> {
        let dir = tempfile::Builder::new().prefix("prism-check-").tempdir()?;
        let mut archive = ZipArchive::new(zip.reopen()?)?;
        ensure!(
            archive.len() == selection.len(),
            "{}",
            tr!("submit.invalid")
        );
        for (index, &item) in selection.iter().enumerate() {
            let file = &self.files[item];
            let entry = archive.by_index(index)?;
            ensure!(
                entry.is_file()
                    && entry.name_raw() == file.path.as_bytes()
                    && entry.size() == file.size
                    && safe_path(&file.path),
                "{}",
                tr!("submit.invalid")
            );
            let dest = project::project_path(dir.path(), &file.path)?;
            fs::create_dir_all(dest.parent().unwrap())?;
            let hash = transfer(
                entry.take(file.size + 1),
                fs::File::create_new(dest)?,
                cancel,
            )?;
            ensure!(file.hash == hash, "{}", tr!("submit.invalid"));
        }
        Ok(dir)
    }

    pub fn verify(&self, selection: &Selection, cancel: &AtomicBool) -> Result<Package> {
        self.check_current()?;
        let zip = self.pack(selection, cancel)?;
        let size = zip.as_file().metadata()?.len();
        let hash = transfer(zip.reopen()?, io::sink(), cancel)?;
        let dir = self.unpack(&zip, selection, cancel)?;
        let output = compiler::submission(
            dir.path(),
            &self.main,
            self.engine,
            compiler::Mode::Submission,
            cancel,
        )?;
        let mut report = PreflightReport::default();
        let (pdf, _) = report.build(output);
        let has_bbl = selection
            .iter()
            .any(|&i| self.files[i].origin == Origin::Generated);
        if !has_bbl
            && self
                .files
                .iter()
                .enumerate()
                .any(|(i, file)| file.origin == Origin::Bibliography && !selection.contains(&i))
        {
            report.compiled = false;
            report.add(&self.main, 1, tr!("submit.missing_bib").into(), "error");
        }
        let (preview, pages) = match pdf {
            Some(data) => match crate::pdf::dimensions(&data) {
                Ok(sizes) => (Some(Arc::new(data)), sizes.len()),
                Err(error) => {
                    // A broken compiler output is a failed verification. The
                    // integrity checks on the ZIP itself have already passed.
                    report.compiled = false;
                    report.add(&self.main, 1, format!("PDF · {error:#}"), "error");
                    (None, 0)
                }
            },
            None => (None, 0),
        };
        self.check_current()?;
        active(cancel)?;
        Ok(Package {
            zip,
            hash,
            size,
            report,
            preview,
            pages,
        })
    }
}

impl Package {
    /// Stage in the destination directory. The UI rechecks the project
    /// settings after this work before committing with persist_noclobber.
    pub fn stage(
        &self,
        dest: &Path,
        confirmed: bool,
        cancel: &AtomicBool,
    ) -> Result<NamedTempFile> {
        ensure!(
            self.report.compiled || confirmed,
            "{}",
            tr!("submit.unverified")
        );
        ensure!(
            dest.extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("zip"))
                && !dest.try_exists()?
                && !dest.is_symlink(),
            "{}",
            tr!("submit.extension")
        );
        let mut file = NamedTempFile::new_in(dest.parent().context("Invalid destination")?)?;
        let hash = transfer(self.zip.reopen()?, &mut file, cancel)?;
        ensure!(hash == self.hash, "{}", tr!("submit.invalid"));
        file.as_file().sync_all()?;
        active(cancel)?;
        Ok(file)
    }
}
