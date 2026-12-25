use super::*;
use crate::latex::plain::{escape, valid_label};
use regex::Regex;
use std::sync::LazyLock;

pub(super) struct ContextInfo {
    pub main: String,
    pub graphicx: bool,
    pub labels: HashSet<String>,
}

impl ContextInfo {
    pub fn new(main: String, sources: impl IntoIterator<Item = (String, String)>) -> Self {
        static LABEL: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"\\label\s*\{([^{}]+)\}").unwrap());
        static PACKAGE: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"\\(?:usepackage|RequirePackage)\s*(?:\[[^]]*\]\s*)?\{([^{}]+)\}").unwrap()
        });
        let mut info = Self {
            main,
            graphicx: false,
            labels: HashSet::new(),
        };
        for (rel, text) in sources {
            let code = latex::code_only(&text);
            if rel == info.main {
                info.graphicx = PACKAGE
                    .captures_iter(&code)
                    .any(|c| c[1].split(',').any(|name| name.trim() == "graphicx"));
            }
            info.labels
                .extend(LABEL.captures_iter(&code).map(|c| c[1].trim().to_string()));
        }
        info
    }

    pub fn output_pdf(&self) -> String {
        Path::new(basename(&self.main))
            .with_extension("pdf")
            .to_string_lossy()
            .into_owned()
    }

    pub fn source(
        &self,
        rel: &str,
        width: &str,
        place: &str,
        caption: &str,
        label: &str,
    ) -> Result<String> {
        let width = width
            .trim()
            .parse::<f32>()
            .context("Enter a percentage between 1 and 100.")?;
        ensure!(
            width.is_finite() && (1.0..=100.0).contains(&width),
            "Width must be between 1 and 100 percent."
        );
        let place = place.trim();
        ensure!(
            place.chars().all(|c| "htbp!".contains(c)) && place.contains(['h', 't', 'b', 'p']),
            "Use h, t, b, p and an optional ! for placement."
        );
        let label = label.trim();
        ensure!(
            valid_label(label),
            "Choose a label with letters, digits or : . _ - /"
        );
        ensure!(
            label.is_empty() || !self.labels.contains(label),
            "Label {label} is already in use."
        );
        ensure!(
            !rel.eq_ignore_ascii_case(&self.output_pdf()),
            "Choose an image other than this document’s PDF."
        );
        let path = relative(&self.main, rel);
        ensure!(
            path.chars()
                .all(|c| c.is_alphanumeric() || " .-_()/".contains(c)),
            "Rename the image or folder to remove LaTeX special characters."
        );
        let mut out = format!(
            "\\begin{{figure}}[{place}]\n  \\centering\n  \\includegraphics[width={:.4}\\linewidth]{{{path}}}\n",
            width / 100.
        );
        if !caption.trim().is_empty() {
            out.push_str(&format!("  \\caption{{{}}}\n", escape(caption)));
        } else if !label.is_empty() {
            out.push_str("  \\refstepcounter{figure}\n");
        }
        if !label.is_empty() {
            out.push_str(&format!("  \\label{{{label}}}\n"));
        }
        out.push_str("\\end{figure}\n");
        Ok(out)
    }
}

// TeX looks up graphics relative to the main input, even in a nested chapter.
fn relative(main: &str, rel: &str) -> String {
    let mut a = main.split('/').collect::<Vec<_>>();
    a.pop();
    let b = rel.split('/').collect::<Vec<_>>();
    let shared = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    format!(
        "{}{}",
        "../".repeat(a.len() - shared),
        b[shared..].join("/")
    )
}

pub(super) struct Asset {
    pub rel: String,
    pub preview: Arc<Image>,
    pub external: bool,
    data: Vec<u8>,
}

pub(super) fn supported(path: &Path) -> bool {
    matches!(
        path.extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase()
            .as_str(),
        "png" | "jpg" | "jpeg" | "pdf"
    )
}

impl Asset {
    pub fn open(root: &Path, from: &Path, main: &str) -> Result<Self> {
        let path = from.canonicalize()?;
        ensure!(supported(&path), "Choose a PNG, JPEG or PDF image.");
        let meta = path.metadata()?;
        ensure!(
            meta.is_file() && meta.len() <= 64 * 1024 * 1024,
            "Choose an image up to 64 MiB."
        );
        let external = !path.starts_with(root);
        let dest = if external {
            let dir = main.rsplit_once('/').map_or_else(
                || "figures".to_string(),
                |(dir, _)| format!("{dir}/figures"),
            );
            project::import_destination(root, &path, &dir)?
        } else {
            path.clone()
        };
        let rel = dest
            .strip_prefix(root)?
            .to_str()
            .context("Invalid image name")?
            .replace(std::path::MAIN_SEPARATOR, "/");
        ensure!(
            project::project_path(root, &rel)? == dest,
            "Invalid image path."
        );
        let data = fs::read(&path)?;
        let preview = if path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("pdf"))
        {
            pdf::thumbnail(&data, 0, 560.)?.0
        } else {
            let format = image::guess_format(&data)?;
            ensure!(
                format == image::ImageFormat::from_path(&path)?,
                "Image contents do not match the extension."
            );
            let (width, height) = image::ImageReader::new(std::io::Cursor::new(&data))
                .with_guessed_format()?
                .into_dimensions()?;
            ensure!(
                width > 0 && height > 0 && u64::from(width) * u64::from(height) <= 48_000_000,
                "Unsupported image dimensions."
            );
            let thumbnail = image::load_from_memory(&data)?.thumbnail(640, 480);
            let mut bytes = std::io::Cursor::new(Vec::new());
            thumbnail.write_to(&mut bytes, image::ImageFormat::Png)?;
            Arc::new(Image::from_bytes(ImageFormat::Png, bytes.into_inner()))
        };
        Ok(Self {
            rel,
            external,
            preview,
            data,
        })
    }

    pub fn commit(&self, root: &Path) -> Result<()> {
        let path = project::project_path(root, &self.rel)?;
        if self.external {
            project::persist_import(&path, self.data.as_slice())
                .context("Cannot import this image. Choose the file again.")?;
        } else {
            ensure!(
                fs::read(path)? == self.data,
                "Image changed on disk. Choose it again."
            );
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{Asset, ContextInfo, relative};
    use crate::{compiler, project};
    use anyhow::Result;
    use std::{fs, sync::atomic::AtomicBool};

    #[test]
    fn nested_chapter_uses_main_directory_and_collision_free_imports() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let dir = temp.path().canonicalize()?;
        let root = dir.join("project");
        let input = dir.join("chart.png");
        image::RgbImage::new(32, 32).save(&input)?;
        project::atomic_write(&root.join("figures/chart.png"), b"existing")?;
        let main = "\\documentclass{article}\n\\usepackage{graphicx}\n\\begin{document}\n\\input{sections/chapter}\n\\end{document}\n";
        project::atomic_write(&root.join("main.tex"), main.as_bytes())?;
        let info = ContextInfo::new("main.tex".into(), [("main.tex".into(), main.to_string())]);
        assert!(info.graphicx);
        let asset = Asset::open(&root, &input, &info.main)?;
        assert!(asset.external);
        assert_eq!(asset.rel, "figures/chart (1).png");
        assert!(!root.join(&asset.rel).exists());
        let source = info.source(
            &asset.rel,
            "65",
            "htbp",
            "Figure results & details",
            "fig:chart",
        )?;
        assert!(source.contains(r"\caption{Figure results \& details}"));
        asset.commit(&root)?;
        assert!(asset.commit(&root).is_err());
        assert_eq!(fs::read(root.join("figures/chart.png"))?, b"existing");
        let existing = Asset::open(&root, &root.join(&asset.rel), &info.main)?;
        assert!(!existing.external);
        existing.commit(&root)?;
        assert_eq!(existing.rel, asset.rel);
        project::atomic_write(&root.join("sections/chapter.tex"), source.as_bytes())?;
        let (tx, _rx) = async_channel::unbounded();
        let pdf = compiler::compile(&root, "main.tex", &AtomicBool::new(false), &tx, false)?;
        assert!(pdf.data.starts_with(b"%PDF"));
        let rendered = crate::pdf::render_page(&pdf.data, 0, 600, false)?;
        let text = rendered.glyphs.iter().map(|g| g.value).collect::<String>();
        assert!(text.contains("Figure results"), "{text}");
        Ok(())
    }

    #[test]
    fn validation_and_live_label_conflicts() {
        let info = ContextInfo::new(
            "book/main.tex".into(),
            [(
                "book/main.tex".into(),
                "% \\usepackage{graphicx}\n\\label{fig:taken}\n% \\label{ok}".into(),
            )],
        );
        assert!(!info.graphicx);
        assert!(info.source("main.pdf", "75", "h", "", "").is_err());
        assert_eq!(relative(&info.main, "art/img.png"), "../art/img.png");
        assert_eq!(relative(&info.main, "book/art/img.png"), "art/img.png");
        assert!(info.source("a.png", "45", "t", "title", "ok").is_ok());
        for (rel, w, p, l) in [
            ("a.png", "NaN", "ht", ""),
            ("a.png", "100", "t", "fig:taken"),
            ("a.png", "45", "t]", ""),
            ("abc%.png", "45", "t", ""),
        ] {
            assert!(info.source(rel, w, p, "", l).is_err());
        }
    }
}
