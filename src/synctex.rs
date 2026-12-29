//! SyncTeX coordinates are converted to PDF points, independent of screen DPI or zoom.
use crate::project;
use anyhow::{Context, Result, ensure};
use flate2::read::GzDecoder;
use std::{
    collections::HashMap,
    fs::File,
    io::{BufRead, BufReader, Read},
    path::Path,
};

const MAX_BYTES: u64 = 96 * 1024 * 1024;

// ReTeX joins the current directory and a relative TeX name with '/'. A
// verbatim Windows path treats both that slash and '.' literally. Restore
// normal drive or UNC syntax before asking Windows to resolve the path.
#[cfg(any(windows, test))]
fn windows_input_name(name: &str) -> String {
    let native = name.replace('/', r"\");
    if let Some(share) = native.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{share}")
    } else if let Some(drive) = native.strip_prefix(r"\\?\")
        && drive.as_bytes().get(1..3) == Some(br":\")
    {
        drive.to_owned()
    } else {
        native
    }
}

#[derive(Default, Debug)]
pub struct SyncMap {
    files: HashMap<u32, String>,
    nodes: Vec<Node>,
}
#[derive(Clone, Copy, Debug)]
pub struct Node {
    pub page: usize,
    pub line: usize,
    pub x: f32,
    pub y: f32,
    tag: u32,
}
impl SyncMap {
    pub fn load(root: &Path, tex: &str) -> Result<Self> {
        let stem = Path::new(tex)
            .file_stem()
            .context("Missing document stem")?
            .to_string_lossy();
        let gzip = project::project_path(root, &format!("{stem}.synctex.gz"))?;
        let src = project::project_path(root, tex)?;
        let parent = src.parent().context("No parent directory")?;
        if gzip.exists() {
            Self::parse(GzDecoder::new(File::open(gzip)?), root, parent)
        } else {
            Self::parse(
                File::open(project::project_path(root, &format!("{stem}.synctex"))?)?,
                root,
                parent,
            )
        }
    }
    /// A preflight writes its own map outside the source tree. Its input
    /// records supplement static analysis without retaining any page nodes.
    pub(crate) fn inputs(root: &Path, tex: &str, map: &Path) -> Result<Vec<String>> {
        ensure!(!map.is_symlink(), "Invalid input map");
        let parent = Path::new(tex).parent().context("No parent directory")?;
        let mut inputs = Vec::new();
        let canonical = root.canonicalize()?;
        let reader = GzDecoder::new(File::open(map)?);
        for line in BufReader::new(reader.take(MAX_BYTES)).lines() {
            let line = line?;
            let Some((_, name)) = line.strip_prefix("Input:").and_then(|s| s.split_once(':'))
            else {
                continue;
            };
            if name.is_empty() || name.len() > 8192 {
                continue;
            }
            #[cfg(windows)]
            let name = &windows_input_name(name);
            // Resolve lexically. No lookup on a path supplied by the map,
            // even for external fonts or packages. The caller intersects
            // these names with the already screened snapshot inventory.
            let path = Path::new(name);
            let base = if path.is_absolute() {
                let Ok(rel) = path
                    .strip_prefix(&canonical)
                    .or_else(|_| path.strip_prefix(root))
                else {
                    continue;
                };
                project::source_reference(Path::new(""), &rel.to_string_lossy())
            } else {
                project::source_reference(parent, name)
            };
            if let Some(path) = base {
                inputs.push(path.to_string_lossy().into_owned());
            }
        }
        Ok(inputs)
    }

    fn parse(r: impl Read, root: &Path, parent: &Path) -> Result<Self> {
        let canonical_root = root.canonicalize()?;
        let mut out = Self::default();
        let (mut mag, mut unit, mut xoff, mut yoff, mut page) = (1000f32, 1f32, 0f32, 0f32, 0usize);
        for line in BufReader::new(r.take(MAX_BYTES)).lines() {
            let line = line?;
            let line = line.trim();
            if let Some(input) = line.strip_prefix("Input:") {
                if let Some((tag, name)) = input.split_once(':')
                    && !name.is_empty()
                    && let Ok(tag) = tag.parse()
                {
                    #[cfg(windows)]
                    let name = &windows_input_name(name);
                    let path = Path::new(name);
                    for candidate in [root.join(path), parent.join(path)] {
                        if let Ok(path) = candidate.canonicalize()
                            && let Ok(rel) = path.strip_prefix(&canonical_root)
                            && path.is_file()
                        {
                            out.files.insert(tag, rel.to_string_lossy().into_owned());
                            break;
                        }
                    }
                }
            } else if let Some(s) = line.strip_prefix("Magnification:") {
                mag = s.trim().parse().unwrap_or(1000.)
            } else if let Some(s) = line.strip_prefix("Unit:") {
                unit = s.trim().parse().unwrap_or(1.)
            } else if let Some(s) = line.strip_prefix("X Offset:") {
                xoff = s.trim().parse().unwrap_or_default()
            } else if let Some(s) = line.strip_prefix("Y Offset:") {
                yoff = s.trim().parse().unwrap_or_default()
            } else if let Some(s) = line.strip_prefix('{') {
                page = s.parse().unwrap_or(0)
            } else if line.starts_with('}') {
                page = 0
            } else if page > 0 && line.starts_with(['[', '(', 'h', 'v', 'k', 'x', 'g', '$']) {
                let mut fields = line[1..].split([':', ',']);
                let Some(tag) = fields.next().and_then(|v| v.parse::<u32>().ok()) else {
                    continue;
                };
                let Some(ln) = fields.next().and_then(|v| v.parse::<usize>().ok()) else {
                    continue;
                };
                if !out.files.contains_key(&tag) || ln == 0 {
                    continue;
                }
                let Some(coords) = line.split(':').nth(1).and_then(|v| v.split_once(',')) else {
                    continue;
                };
                let (Ok(x), Ok(y)) = (coords.0.parse::<f32>(), coords.1.parse::<f32>()) else {
                    continue;
                };
                let factor = unit * mag / (1000. * 65536.) * 72. / 72.27;
                out.nodes.push(Node {
                    tag,
                    page,
                    line: ln,
                    x: x * factor + xoff,
                    y: y * factor + yoff,
                });
                ensure!(out.nodes.len() <= 2_000_000, "SyncTeX file too large");
            } else if line.starts_with("Postamble:") {
                break;
            }
        }
        Ok(out)
    }
    pub fn inverse(&self, page: usize, x: f32, y: f32) -> Option<(&str, usize)> {
        let dist = |n: &Node| (n.x - x).powi(2) + (n.y - y).powi(2);
        let near = self
            .nodes
            .iter()
            .filter(|n| n.page == page)
            .min_by(|a, b| dist(a).total_cmp(&dist(b)))?;
        Some((self.files.get(&near.tag)?, near.line))
    }
    pub fn forward(&self, file: &str, line: usize) -> Option<Node> {
        let file = Path::new(file);
        self.nodes
            .iter()
            .filter(|n| self.files.get(&n.tag).is_some_and(|s| Path::new(s) == file))
            .min_by_key(|n| n.line.abs_diff(line))
            .copied()
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preflight_maps_keep_only_project_relative_inputs() -> Result<()> {
        use std::io::Write;
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().canonicalize()?;
        let map = root.join("recorded.gz");
        let mut gz =
            flate2::write::GzEncoder::new(File::create(&map)?, flate2::Compression::fast());
        writeln!(gz, "Input:1:./chapters/section.tex")?;
        writeln!(gz, "Input:2:../shared.sty")?;
        writeln!(gz, "Input:3:../../outside.tex")?;
        writeln!(gz, "Input:4:{}", root.join("paper/local.cls").display())?;
        writeln!(
            gz,
            "Input:5:{}",
            root.parent().unwrap().join("outside.cls").display()
        )?;
        gz.finish()?;
        let inputs = SyncMap::inputs(&root, "paper/main.tex", &map)?;
        assert_eq!(
            inputs.iter().map(Path::new).collect::<Vec<_>>(),
            [
                Path::new("paper/chapters/section.tex"),
                Path::new("shared.sty"),
                Path::new("paper/local.cls")
            ]
        );
        Ok(())
    }

    #[test]
    fn windows_retex_input_names_use_normal_path_syntax() {
        assert_eq!(
            windows_input_name(r"\\?\C:\Users\Writer\Dự án/./main.tex"),
            r"C:\Users\Writer\Dự án\.\main.tex"
        );
        assert_eq!(
            windows_input_name("//?/UNC/server/papers/chapter.tex"),
            r"\\server\papers\chapter.tex"
        );
        assert_eq!(windows_input_name("./main.tex"), r".\main.tex");
    }

    #[test]
    fn absolute_retex_inputs_resolve_inside_the_project() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().join("Dự án");
        project::atomic_write(&root.join("main.tex"), b"")?;
        project::atomic_write(&dir.path().join("outside.tex"), b"")?;
        let cwd = root.canonicalize()?;
        let data = format!(
            "Input:1:{0}/./main.tex\nInput:2:{0}/../outside.tex\nContent:\n{{1\nx1,4:0,0\nx2,6:0,0\n}}\n",
            cwd.display()
        );
        let map = SyncMap::parse(data.as_bytes(), &root, &root)?;
        assert_eq!(map.nodes.len(), 1);
        assert_eq!(map.forward("main.tex", 4).unwrap().page, 1);
        assert_eq!(map.inverse(1, 0., 0.), Some(("main.tex", 4)));
        Ok(())
    }

    #[test]
    fn positions_are_bounded_to_the_project() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().canonicalize()?;
        project::atomic_write(&root.join("source/chapter.tex"), b"")?;
        let data=b"Input:2:source/chapter.tex\nInput:3:/etc/hosts\nUnit:1\nX Offset:3\nY Offset:9\nContent:\n{2\n(2,13:65536,65536:1000\nx2,15:65536,196608\nx3,4:0,0\n}\n";
        let m = SyncMap::parse(&data[..], &root, &root)?;
        assert_eq!(m.nodes.len(), 2);
        let (file, line) = m.inverse(2, 4., 12.).unwrap();
        assert_eq!(Path::new(file), Path::new("source/chapter.tex"));
        assert_eq!(line, 15);
        assert_eq!(m.inverse(1, 0., 0.), None);
        let node = m.forward("source/chapter.tex", 12).unwrap();
        assert!((node.x - 4.).abs() < 0.01 && (node.y - 10.).abs() < 0.01);
        Ok(())
    }
}
