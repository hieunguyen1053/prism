//! Drafts have their own input tree and output directory. The final publisher
//! never sees these bytes, even when an editor changes during compilation.
use super::*;
use crate::bibliography::Files;

const PREFIX: &str =
    r"\PassOptionsToPackage{draft}{graphics}\PassOptionsToPackage{draft}{graphicx}";
const LIMIT: u64 = 1024 * 1024 * 1024;

pub(super) fn preview(
    root: &Path,
    tex: &str,
    buffers: &Files,
    cancel: &AtomicBool,
    tx: &Sender<Message>,
    options: Run,
) -> Result<Build> {
    let started = Instant::now();
    let original = project::project_path(root, tex)?;
    ensure!(original.is_file(), "Main document missing");
    let stem = original
        .file_stem()
        .context("Missing document name")?
        .to_string_lossy();
    let pdf = format!("{stem}.pdf");
    let sync = format!("{stem}.synctex.gz");
    let stamp = report::input_stamp(root, tex, &pdf, Some(buffers))?;
    let _ = tx.try_send(Message::Sources(stamp));
    let scratch = tempfile::Builder::new().prefix("prism-draft-").tempdir()?;
    let input = scratch.path().join("src");
    let out = scratch.path().join("out");
    fs::create_dir(&input)?;
    fs::create_dir(&out)?;
    let mut total = 0u64;
    for entry in project::walk(root) {
        ensure!(!cancel.load(Ordering::Acquire), "Compilation cancelled");
        let entry = entry?;
        if !entry.file_type().is_file() {
            continue;
        }
        let rel = entry.path().strip_prefix(root)?;
        if rel == Path::new(&pdf) || rel == Path::new(&sync) {
            continue;
        }
        total = total.saturating_add(entry.metadata()?.len());
        ensure!(
            total <= LIMIT,
            "Draft snapshots support up to 1 GiB of visible project files. Turn off “Skip images (draft mode)” under Recompile."
        );
        let target = input.join(rel);
        fs::create_dir_all(target.parent().context("Invalid draft path")?)?;
        if rel == Path::new(tex) {
            let text = if let Some(source) = buffers.get(tex) {
                source.clone()
            } else {
                project::read(root, tex)?
            };
            // Preserve source line numbers for diagnostics. Only the private
            // snapshot gets the graphics package options.
            fs::write(
                target,
                format!("{PREFIX}{}", text.trim_start_matches('\u{feff}')),
            )?;
        } else if let Some(text) = rel.to_str().and_then(|name| buffers.get(name)) {
            fs::write(target, text)?;
        } else {
            fs::copy(entry.path(), target)?;
        }
    }
    let path = project::project_path(&input, tex)?;
    let request = options.request(&input, &path, &out, Mode::Draft, Some(stamp))?;
    let data = typeset(request, cancel, tx)?;
    ensure!(!cancel.load(Ordering::Acquire), "Compilation cancelled");
    ensure!(
        report::input_stamp(root, tex, &pdf, Some(buffers))? == stamp,
        "The project changed. Refresh the draft."
    );
    Ok(Build {
        tex: tex.into(),
        pdf,
        data,
        map: SyncMap::default(),
        elapsed: started.elapsed(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage};

    fn shows_red(data: &[u8]) -> Result<bool> {
        let document = mupdf::Document::from_bytes(data, "application/pdf")?;
        let page = document.load_page(0)?;
        let rendered = crate::pdf::page_image(&page, 800)?.to_rgb8();
        Ok(rendered
            .pixels()
            .any(|p| p[0] > 190 && p[1] < 45 && p[2] < 45))
    }

    fn paper(root: &Path, images: usize) -> Result<()> {
        let mut text = String::from(
            r"\documentclass{article}
\usepackage{graphicx}
\begin{document}
\input{intro}
",
        );
        project::atomic_write(&root.join("intro.tex"), b"Example.")?;
        for i in 0..images {
            let pixels = RgbImage::from_fn(960, 640, |x, y| {
                let n = x
                    .wrapping_mul(719)
                    .wrapping_add(y.wrapping_mul(1347))
                    .wrapping_add(i as u32 * 75);
                Rgb([
                    220 + (n % 32) as u8,
                    (n.rotate_left(7) % 28) as u8,
                    (n % 27) as u8,
                ])
            });
            pixels.save(root.join(format!("image{i}.png")))?;
            text.push_str(&format!(
                "\\includegraphics[width=105pt]{{image{i}.png}} \n"
            ));
        }
        text.push_str(r"\end{document}");
        project::atomic_write(&root.join("main.tex"), text.as_bytes())?;
        Ok(())
    }

    #[test]
    fn autosave_does_not_invalidate_the_same_draft_input() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let file = root.join("main.tex");
        fs::write(&file, "before")?;
        fs::write(root.join("chapter.tex"), "one")?;
        let buffers = Files::from([("main.tex".into(), "editor text".into())]);
        let draft = || report::input_stamp(root, "main.tex", "main.pdf", Some(&buffers));
        let original = draft()?;
        let saved = report::source_stamp(root, "main.tex", "main.pdf")?;
        project::atomic_write(&file, b"editor text")?;
        assert_eq!(draft()?, original);
        assert_ne!(report::source_stamp(root, "main.tex", "main.pdf")?, saved);
        project::atomic_write(&root.join("chapter.tex"), b"two")?;
        assert_ne!(draft()?, original);
        let updated = draft()?;
        fs::remove_file(file)?;
        assert_ne!(draft()?, updated);
        Ok(())
    }

    #[test]
    fn draft_placeholders_and_failures_keep_final_output() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().canonicalize()?;
        paper(&root, 6)?;
        let file = "main.tex";
        let saved = fs::read(root.join(file))?;
        let (tx, _rx) = async_channel::unbounded();
        let cancel = AtomicBool::new(false);
        let full = compile(&root, file, &cancel, &tx, Default::default())?;
        let map = fs::read(root.join("main.synctex.gz"))?;
        ensure!(
            shows_red(&full.data)?,
            "Normal preview did not contain the red images"
        );
        let mut buffers = Files::from([("intro.tex".to_owned(), "Unsaved text.".to_owned())]);
        let draft = preview(&root, file, &buffers, &cancel, &tx, Default::default())?;
        let letters: String = crate::pdf::render_page(&draft.data, 0, 640, false)?
            .glyphs
            .iter()
            .map(|g| g.value)
            .collect();
        ensure!(
            letters.contains("image0.png") && letters.contains("Unsaved"),
            "Expected placeholder and buffer text, saw {letters:?}"
        );
        ensure!(!shows_red(&draft.data)?, "Draft rendered an image");
        ensure!(draft.map.forward(file, 3).is_none());
        buffers.insert(
            file.into(),
            r"\documentclass{article}\begin{document}\prismUndefined\end{document}".into(),
        );
        ensure!(preview(&root, file, &buffers, &cancel, &tx, Default::default()).is_err());
        ensure!(
            preview(
                &root,
                file,
                &Files::default(),
                &AtomicBool::new(true),
                &tx,
                Default::default()
            )
            .is_err()
        );
        assert_eq!(fs::read(root.join(file))?, saved);
        assert_eq!(fs::read(root.join("intro.tex"))?, b"Example.");
        assert_eq!(fs::read(root.join("main.pdf"))?, full.data);
        assert_eq!(fs::read(root.join("main.synctex.gz"))?, map);
        let final_build = compile(&root, file, &cancel, &tx, Default::default())?;
        ensure!(shows_red(&final_build.data)?);
        Ok(())
    }

    #[test]
    #[ignore = "local timing comparison"]
    fn compare_image_heavy_builds() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().canonicalize()?;
        paper(&root, 18)?;
        let (tx, _rx) = async_channel::unbounded();
        let cancel = AtomicBool::new(false);
        let mut times = [Vec::new(), Vec::new()];
        for i in 0..4 {
            for draft in [i % 2 == 0, i % 2 != 0] {
                let build = if draft {
                    preview(
                        &root,
                        "main.tex",
                        &Files::default(),
                        &cancel,
                        &tx,
                        Default::default(),
                    )?
                } else {
                    compile(&root, "main.tex", &cancel, &tx, Default::default())?
                };
                if i != 0 {
                    times[draft as usize].push(build.elapsed.as_millis());
                }
                ensure!(shows_red(&build.data)? != draft);
            }
        }
        for values in &mut times {
            values.sort_unstable()
        }
        eprintln!(
            "18 PNG files, 960 x 640, one warmup per mode. Final {:?} ms. Draft {:?} ms.",
            times[0], times[1]
        );
        Ok(())
    }
}
