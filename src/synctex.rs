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
    fn parse(r: impl Read, root: &Path, parent: &Path) -> Result<Self> {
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
                    let path = Path::new(name);
                    for candidate in [root.join(path), parent.join(path)] {
                        if let Ok(path) = candidate.canonicalize()
                            && let Ok(rel) = path.strip_prefix(root)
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
        self.nodes
            .iter()
            .filter(|n| self.files.get(&n.tag).is_some_and(|s| s == file))
            .min_by_key(|n| n.line.abs_diff(line))
            .copied()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn positions_are_bounded_to_the_project() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().canonicalize()?;
        project::atomic_write(&root.join("source/chapter.tex"), b"")?;
        let data=b"Input:2:source/chapter.tex\nInput:3:/etc/hosts\nUnit:1\nX Offset:3\nY Offset:9\nContent:\n{2\n(2,13:65536,65536:1000\nx2,15:65536,196608\nx3,4:0,0\n}\n";
        let m = SyncMap::parse(&data[..], &root, &root)?;
        assert_eq!(m.nodes.len(), 2);
        assert_eq!(m.inverse(2, 4., 12.), Some(("source/chapter.tex", 15)));
        assert_eq!(m.inverse(1, 0., 0.), None);
        let node = m.forward("source/chapter.tex", 12).unwrap();
        assert!((node.x - 4.).abs() < 0.01 && (node.y - 10.).abs() < 0.01);
        Ok(())
    }
}
