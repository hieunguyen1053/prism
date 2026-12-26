use anyhow::Result;
use mupdf::{Colorspace, Document, Matrix};
use std::sync::Arc;
pub fn thumbnail(bytes: &[u8], index: usize, width: f32) -> Result<(Arc<gpui::Image>, usize)> {
    let doc = Document::from_bytes(bytes, "application/pdf")?;
    let page = doc.load_page(index as i32)?;
    let size = page.bounds()?;
    let scale = (width / size.width()).min(4096. / size.height());
    ensure!(
        scale.is_finite() && scale > 0. && size.width() > 0. && size.height() > 0.,
        "Invalid thumbnail size"
    );
    let pix = page.to_pixmap(
        &Matrix::new_scale(scale, scale),
        &Colorspace::device_rgb(),
        false,
        true,
    )?;
    let mut v = vec![];
    pix.write_to(&mut v, mupdf::ImageFormat::PNG)?;
    Ok((
        Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Png, v)),
        doc.page_count()? as usize,
    ))
}

use anyhow::{Context, ensure};
use gpui::RenderImage;
use image::{Frame, RgbaImage};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Region {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
impl Region {
    pub fn between(a: (f32, f32), b: (f32, f32)) -> Self {
        Self {
            x: a.0.min(b.0),
            y: a.1.min(b.1),
            w: (a.0 - b.0).abs(),
            h: (a.1 - b.1).abs(),
        }
    }
    fn distance(self, x: f32, y: f32) -> f32 {
        let dx = (self.x - x).max(0.).max(x - self.x - self.w);
        let dy = (self.y - y).max(0.).max(y - self.y - self.h);
        dx * dx + dy * dy * 4.
    }
}
#[derive(Clone, Debug)]
pub struct Glyph {
    pub value: char,
    pub line: usize,
    pub bounds: Region,
}
#[derive(Clone, Debug)]
pub struct Selection {
    pub text: String,
    pub areas: Vec<Region>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Destination {
    Page(usize),
    External(String),
}
pub struct Link {
    pub area: Region,
    pub destination: Destination,
}
fn external_link(raw: &str) -> Option<Destination> {
    if raw.len() > 8192 || raw.chars().any(char::is_control) {
        return None;
    }
    let url = url::Url::parse(raw).ok()?;
    (matches!(url.scheme(), "http" | "https" | "mailto")
        && url.username().is_empty()
        && url.password().is_none())
    .then(|| Destination::External(url.to_string()))
}
fn links(page: mupdf::Page) -> Vec<Link> {
    use mupdf::pdf::{
        PdfPage,
        links::{PdfAction, PdfDestination},
    };
    let Ok(page) = PdfPage::try_from(page) else {
        return vec![];
    };
    let Ok(links) = page.resolved_links() else {
        return vec![];
    };
    links
        .flatten()
        .filter_map(|link| {
            let destination = match link.action.into_pdf_action() {
                PdfAction::GoTo(PdfDestination::Page { page, .. }) => {
                    Destination::Page(page as usize)
                }
                PdfAction::Uri(raw) => external_link(&raw)?,
                _ => return None,
            };
            let b = link.bounds;
            let area = Region::between((b.x0, b.y0), (b.x1, b.y1));
            (area.w > 0.
                && area.h > 0.
                && [area.x, area.y, area.w, area.h]
                    .iter()
                    .all(|v| v.is_finite()))
            .then_some(Link { destination, area })
        })
        .collect()
}
// Match the reference's invert(1) hue-rotate(180deg) PDF filter.
fn invert_paper(pixels: &mut RgbaImage) {
    for pixel in pixels.pixels_mut() {
        let [r, g, b, _] = pixel.0;
        let adjustment = 255. - 2. * (r as f32 * 0.213 + g as f32 * 0.715 + b as f32 * 0.072);
        for c in &mut pixel.0[..3] {
            *c = (*c as f32 + adjustment).round().clamp(0., 255.) as u8;
        }
    }
}
pub struct Raster {
    pub links: Vec<Link>,
    pub image: Arc<RenderImage>,
    pub glyphs: Vec<Glyph>,
    pub pixels: u32,
    pub inverted: bool,
}
impl Raster {
    fn nearest(&self, (x, y): (f32, f32)) -> Option<usize> {
        self.glyphs
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| a.bounds.distance(x, y).total_cmp(&b.bounds.distance(x, y)))
            .map(|(i, _)| i)
    }
    pub fn select(&self, from: (f32, f32), to: (f32, f32)) -> Option<Selection> {
        let a = self.nearest(from)?;
        let b = self.nearest(to)?;
        let mut text = String::new();
        let mut areas: Vec<Region> = Vec::new();
        let mut last_line = None;
        for glyph in &self.glyphs[a.min(b)..=a.max(b)] {
            let r = glyph.bounds;
            if last_line == Some(glyph.line)
                && let Some(area) = areas.last_mut()
            {
                let x = area.x.min(r.x);
                let y = area.y.min(r.y);
                area.w = (area.x + area.w).max(r.x + r.w) - x;
                area.h = (area.y + area.h).max(r.y + r.h) - y;
                area.x = x;
                area.y = y;
            } else {
                if last_line.is_some() {
                    text.push('\n');
                }
                last_line = Some(glyph.line);
                areas.push(r);
            }
            text.push(glyph.value);
        }
        Some(Selection { text, areas })
    }
}

pub fn dimensions(bytes: &[u8]) -> Result<Vec<(f32, f32)>> {
    let doc = Document::from_bytes(bytes, "application/pdf")?;
    let n = doc.page_count()?;
    ensure!(n > 0 && n <= 100000, "Invalid page count");
    (0..n)
        .map(|i| {
            let bounds = doc.load_page(i)?.bounds()?;
            let (w, h) = (bounds.width(), bounds.height());
            ensure!(
                w.is_finite() && h.is_finite() && w > 0. && h > 0.,
                "Invalid page size"
            );
            Ok((w, h))
        })
        .collect()
}

/// Render a page for model input, independent of zoom and dark mode.
pub fn page_image(page: &mupdf::Page, long_edge: u32) -> Result<image::DynamicImage> {
    let bounds = page.bounds()?;
    let (w, h) = (bounds.width(), bounds.height());
    ensure!(
        w.is_finite() && h.is_finite() && w > 0. && h > 0.,
        "Invalid page size"
    );
    let scale = long_edge as f32 / w.max(h);
    ensure!(scale.is_finite() && scale > 0., "Invalid page scale");
    let pix = page.to_pixmap(
        &Matrix::new_scale(scale, scale),
        &Colorspace::device_rgb(),
        false,
        true,
    )?;
    let pixels = image::RgbImage::from_raw(pix.width(), pix.height(), pix.samples().to_vec())
        .context("Cannot render page in RGB")?;
    Ok(image::DynamicImage::ImageRgb8(pixels))
}

fn render_pixels(page: &mupdf::Page, width: u32) -> Result<RgbaImage> {
    let bounds = page.bounds()?;
    let scale = (width.clamp(1, 5200) as f32 / bounds.width()).min(5200. / bounds.height());
    ensure!(scale.is_finite() && scale > 0., "Invalid page scale");
    let pix = page.to_pixmap(
        &Matrix::new_scale(scale, scale),
        &Colorspace::device_rgb(),
        false,
        true,
    )?;
    let (w, h) = (pix.width(), pix.height());
    ensure!(
        pix.samples().len() == w as usize * h as usize * 3,
        "Unexpected MuPDF colorspace"
    );
    let mut rgba = Vec::with_capacity(w as usize * h as usize * 4);
    for c in pix.samples().as_chunks::<3>().0 {
        rgba.extend_from_slice(&[c[0], c[1], c[2], 255]);
    }
    RgbaImage::from_raw(w, h, rgba).context("Cannot render page")
}
pub fn as_gpui(mut pixels: RgbaImage) -> Arc<RenderImage> {
    for p in pixels.pixels_mut() {
        p.0.swap(0, 2);
    }
    Arc::new(RenderImage::new([Frame::new(pixels)]))
}

/// A picker page is drawn directly by GPUI without a PNG encode/decode round trip.
pub struct PreviewPage {
    pub image: Arc<RenderImage>,
    pub pages: usize,
    pub ratio: f32,
}

pub fn preview_page(bytes: &[u8], index: usize, width: u32) -> Result<PreviewPage> {
    let doc = Document::from_bytes(bytes, "application/pdf")?;
    let page = doc.load_page(index as i32)?;
    let pixels = render_pixels(&page, width)?;
    Ok(PreviewPage {
        ratio: pixels.width() as f32 / pixels.height() as f32,
        pages: doc.page_count()? as usize,
        image: as_gpui(pixels),
    })
}

pub fn render_page(bytes: &[u8], index: usize, width: u32, inverted: bool) -> Result<Raster> {
    let doc = Document::from_bytes(bytes, "application/pdf")?;
    let page = doc.load_page(index as i32)?;
    let mut rgba = render_pixels(&page, width)?;
    if inverted {
        invert_paper(&mut rgba);
    }
    let mut glyphs = vec![];
    if let Ok(t) = page.to_text_page(mupdf::TextPageFlags::empty()) {
        let mut line = 0;
        for b in t.blocks() {
            for l in b.lines() {
                line += 1;
                for g in l.chars() {
                    let Some(value) = g.r#char() else { continue };
                    let q = g.quad();
                    let bounds = Region::between((q.ul.x, q.ul.y), (q.lr.x, q.lr.y));
                    glyphs.push(Glyph {
                        value,
                        line,
                        bounds,
                    });
                }
            }
        }
    }
    Ok(Raster {
        image: as_gpui(rgba),
        glyphs,
        pixels: width,
        inverted,
        links: links(page),
    })
}

pub fn capture_page(bytes: &[u8], page: usize, r: Region) -> Result<Vec<u8>> {
    let doc = Document::from_bytes(bytes, "application/pdf")?;
    let page = doc.load_page(page as i32)?;
    let bounds = page.bounds()?;
    let pixels = render_pixels(&page, (bounds.width() * 2.).ceil() as u32)?;
    let scale = pixels.width() as f32 / bounds.width();
    crop_png(
        &pixels,
        Region {
            x: r.x * scale,
            y: r.y * scale,
            w: r.w * scale,
            h: r.h * scale,
        },
    )
}
pub fn crop_png(pixels: &RgbaImage, r: Region) -> Result<Vec<u8>> {
    let x = r.x.max(0.).floor() as u32;
    let y = r.y.max(0.).floor() as u32;
    let w = ((r.x + r.w).ceil() as u32)
        .min(pixels.width())
        .saturating_sub(x);
    let h = ((r.y + r.h).ceil() as u32)
        .min(pixels.height())
        .saturating_sub(y);
    ensure!(w > 1 && h > 1, "Select a larger area");
    let crop = image::imageops::crop_imm(pixels, x, y, w, h).to_image();
    let mut bytes = std::io::Cursor::new(Vec::new());
    crop.write_to(&mut bytes, image::ImageFormat::Png)?;
    Ok(bytes.into_inner())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn link_policy_and_dark_paper() {
        for rejected in [
            "javascript:alert(1)",
            "file:///tmp/page.pdf",
            "https://user:pass@example.org",
            "invalid",
        ] {
            assert!(external_link(rejected).is_none())
        }
        for accepted in [
            "https://example.org",
            "mailto:author@example.org",
            "http://example.org",
        ] {
            assert!(external_link(accepted).is_some())
        }
        let mut pixels = image::RgbaImage::from_raw(
            3,
            1,
            vec![255, 255, 255, 255, 0, 0, 0, 255, 0, 0, 255, 255],
        )
        .unwrap();
        invert_paper(&mut pixels);
        assert_eq!(pixels.get_pixel(0, 0).0, [0, 0, 0, 255]);
        assert_eq!(pixels.get_pixel(1, 0).0, [255, 255, 255, 255]);
        let color = pixels.get_pixel(2, 0);
        assert!(color[2] > color[0] && color[2] > color[1]);
    }
    #[test]
    fn select_and_capture_real_pdf() -> Result<()> {
        let pdf = include_bytes!("../assets/templates/research-article.pdf");
        let dims = dimensions(pdf)?;
        assert!(!dims.is_empty());
        let rendered = render_page(pdf, 0, 640, false)?;
        let p = rendered.glyphs.first().unwrap().bounds;
        let s = rendered.select((p.x, p.y), (dims[0].0, dims[0].1)).unwrap();
        assert!(s.text.contains("Introduction"));
        assert!(s.areas.len() > 1);
        let png = capture_page(
            pdf,
            0,
            Region {
                x: 0.,
                y: 0.,
                w: 50.,
                h: 25.,
            },
        )?;
        // The A4 fixture has a fractional width in points. The full-page
        // raster and the crop both round outward to whole pixels.
        let scale = (dims[0].0 * 2.).ceil() / dims[0].0;
        let crop = image::load_from_memory(&png)?;
        assert_eq!(crop.width(), (50. * scale).ceil() as u32);
        assert_eq!(crop.height(), (25. * scale).ceil() as u32);
        let doc = Document::from_bytes(pdf, "application/pdf")?;
        assert!(page_image(&doc.load_page(0)?, 512)?.height() <= 513);
        Ok(())
    }
}

/// A hover never needs to download packages or read the project working directory.
pub fn formula(source: &str) -> Result<Arc<gpui::Image>> {
    let (body, display) = crate::latex::parse_math(source).context("Not a math expression")?;
    ensure!(
        body.len() < 4096 && !body.contains("^^"),
        "Preview too long"
    );
    let command = regex::Regex::new(r"\\([A-Za-z@]+)")?;
    const DENY: &[&str] = &[
        "input",
        "include",
        "open",
        "read",
        "write",
        "catcode",
        "special",
        "csname",
        "file",
        "def",
        "let",
        "expand",
        "usepackage",
        "output",
        "primitive",
        "every",
        "loop",
        "repeat",
        "new",
        "directlua",
        "endgroup",
        "begingroup",
        "shipout",
        "document",
        "font",
        "pdffile",
        "jobname",
    ];
    for cap in command.captures_iter(&body) {
        let name = cap[1].to_ascii_lowercase();
        ensure!(
            !DENY.iter().any(|s| name.contains(s)),
            "Unsupported math command"
        );
    }
    let env = if source.contains("\\begin{align") || body.contains('&') {
        "aligned"
    } else {
        "gathered"
    };
    let inner = if display {
        format!("\\displaystyle\\begin{{{env}}}{body}\\end{{{env}}}")
    } else {
        body
    };
    let data = format!(
        "\\documentclass[12pt]{{article}}\n\\XeTeXinputnormalization=1\n\\usepackage{{amsmath,amssymb}}\n\\pagestyle{{empty}}\n\\begin{{document}}\n${inner}$\n\\end{{document}}\n"
    );
    let tmp = tempfile::tempdir()?;
    std::fs::write(tmp.path().join("equation.tex"), data)?;
    let mut child = crate::runtime::tectonic()?
        .current_dir(tmp.path())
        .args(["--only-cached", "--reruns", "0", "equation.tex"])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()?;
    let start = std::time::Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if start.elapsed().as_secs() > 4 {
            let _ = child.kill();
            let _ = child.wait();
            anyhow::bail!("Formula timed out");
        }
        std::thread::sleep(std::time::Duration::from_millis(15));
    };
    ensure!(status.success(), "Cannot render formula");
    let doc = Document::from_bytes(
        &std::fs::read(tmp.path().join("equation.pdf"))?,
        "application/pdf",
    )?;
    let page = doc.load_page(0)?;
    let pixels = render_pixels(&page, 1050)?;
    let (mut l, mut t, mut r, mut b) = (pixels.width(), pixels.height(), 0, 0);
    for (x, y, p) in pixels.enumerate_pixels() {
        if p[0] < 210 {
            l = l.min(x);
            r = r.max(x);
            t = t.min(y);
            b = b.max(y);
        }
    }
    ensure!(l < r && t < b, "Empty formula");
    let data = crop_png(
        &pixels,
        Region {
            x: l.saturating_sub(6) as f32,
            y: t.saturating_sub(6) as f32,
            w: (r - l + 12) as f32,
            h: (b - t + 12) as f32,
        },
    )?;
    Ok(Arc::new(gpui::Image::from_bytes(
        gpui::ImageFormat::Png,
        data,
    )))
}
#[test]
fn hover_formula() {
    formula(r"$x+y$").unwrap();
    assert!(formula(r"$\input{example}$").is_err());
}

#[test]
fn hover_preserves_vietnamese_accents_in_math_text() {
    use unicode_normalization::UnicodeNormalization;
    let source = r"$v = \text{vận tốc ở Huế}$";
    let composed = formula(source).unwrap();
    let decomposed = formula(&source.nfd().collect::<String>()).unwrap();
    assert!(composed.bytes == decomposed.bytes);
    assert!(composed.bytes != formula(r"$v = \text{van toc o Hue}$").unwrap().bytes);
}
