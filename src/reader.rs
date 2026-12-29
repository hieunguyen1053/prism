//! Document conversion shared by Read, @ mentions and explicit attachments.
//! Image data stays out of action summaries, persisted tool results and logs.
use crate::{pdf, project::Kind};
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use image::{DynamicImage, GenericImageView, ImageFormat, ImageReader, codecs::jpeg::JpegEncoder};
use pdf_inspector::PdfClassification;
use std::{
    fs::OpenOptions,
    io::{Cursor, Read},
    path::Path,
};

pub const MAX_RESULT: usize = 96 * 1024;
pub const MAX_IMAGES: usize = 24 * 1024 * 1024;
pub const INLINE_PAGES: u32 = 10;
const PAGE_LIMIT: u32 = 20;
pub(crate) const FILE_LIMIT: u64 = 64 * 1024 * 1024;

#[derive(Debug)]
pub struct PagesTooLarge;
impl std::fmt::Display for PagesTooLarge {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(
            "Images exceed 24 MB. Call Read again with a smaller page range. No pages returned.",
        )
    }
}
impl std::error::Error for PagesTooLarge {}

#[derive(Debug, PartialEq)]
pub enum Part {
    Text(String),
    Image(String),
}

#[derive(Debug)]
pub struct Output {
    pub parts: Vec<Part>,
    /// An implicit size cap cut this read short. A deliberate line range
    /// that fits within the cap still counts as a source read.
    pub partial: bool,
}

impl Output {
    pub fn text(s: impl Into<String>) -> Self {
        Self::new(vec![Part::Text(s.into())])
    }
    pub fn new(parts: Vec<Part>) -> Self {
        Self {
            parts,
            partial: false,
        }
    }
    pub fn image_bytes(&self) -> usize {
        self.parts.iter().map(Part::image_bytes).sum()
    }
    pub fn summary(&self) -> String {
        self.parts
            .iter()
            .filter_map(|part| match part {
                Part::Text(text) => Some(text.as_str()),
                Part::Image(_) => None,
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

impl Part {
    pub fn image_bytes(&self) -> usize {
        match self {
            Part::Image(url) => url.len(),
            Part::Text(_) => 0,
        }
    }
}

pub fn bytes(path: &Path) -> Result<Vec<u8>> {
    // A project can contain pipes. Opening one as a regular file would
    // otherwise block the reader even after the turn was cancelled.
    ensure!(path.symlink_metadata()?.is_file(), "Choose a regular file");
    let file = open_regular_file(path).context("Cannot open document")?;
    let meta = file.metadata()?;
    ensure!(
        meta.is_file() && meta.len() <= FILE_LIMIT,
        "Choose a regular file up to 64 MB"
    );
    let mut bytes = Vec::new();
    file.take(FILE_LIMIT + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= FILE_LIMIT, "File exceeds 64 MB");
    Ok(bytes)
}

/// Read a bounded source prefix without loading the rest of a large document.
/// A split UTF-8 character at the boundary is safe to drop.
pub(crate) fn text_prefix(path: &Path, limit: usize) -> Result<String> {
    ensure!(path.symlink_metadata()?.is_file(), "Choose a regular file");
    let file = open_regular_file(path)?;
    ensure!(file.metadata()?.is_file(), "Choose a regular file");
    let mut data = Vec::new();
    file.take(limit as u64).read_to_end(&mut data)?;
    ensure!(!data.contains(&0), "Binary file");
    if let Err(error) = std::str::from_utf8(&data) {
        ensure!(
            data.len() == limit && error.error_len().is_none(),
            "Invalid UTF-8"
        );
        data.truncate(error.valid_up_to());
    }
    Ok(String::from_utf8(data)?)
}

#[cfg(unix)]
fn open_regular_file(path: &Path) -> std::io::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
}

#[cfg(windows)]
fn open_regular_file(path: &Path) -> std::io::Result<std::fs::File> {
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT,
    };
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "Choose a regular file",
        ));
    }
    Ok(file)
}

pub enum Document {
    Text(String),
    Markdown(String),
    Image(String),
    Pdf(Vec<u8>, PdfClassification),
}

/// Keep displayed line numbers and resume offsets aligned with the editor.
/// A zero count requests the default window, including its partial-read guard.
pub(crate) fn line_window(offset: Option<usize>, limit: Option<usize>) -> (usize, usize) {
    let start = offset.unwrap_or(1).max(1);
    let count = limit.filter(|&n| n != 0).unwrap_or(2000).min(4000);
    (start, count)
}

/// Some strict tool adapters fill unused numeric fields with zero instead of
/// null. Keep explicit page ranges and treat an offset of zero on a PDF as the
/// first page when no range was supplied.
pub(crate) fn page_selection(
    pdf: bool,
    offset: Option<usize>,
    pages: Option<&str>,
) -> Option<&str> {
    if pdf && offset == Some(0) {
        pages.or(Some("0"))
    } else {
        pages.filter(|page| pdf || page.trim() != "0")
    }
}

impl Document {
    pub fn parse(path: &Path, bytes: Vec<u8>) -> Result<Self> {
        // A valid LaTeX source can mention the %PDF- signature in a comment.
        let source = matches!(
            Kind::from_name(&path.to_string_lossy()),
            Some(Kind::Tex | Kind::Bib | Kind::Style)
        );
        let format = if source && !bytes.contains(&0) && std::str::from_utf8(&bytes).is_ok() {
            None
        } else {
            anydoc::Format::from_bytes(&bytes).or_else(|| anydoc::Format::from_path(path))
        };
        if let Some(format) = format {
            if format == anydoc::Format::Pdf {
                let info = pdf_inspector::classify_pdf_mem(&bytes).context(
                    "Cannot inspect PDF. Check for a damaged or password-protected file",
                )?;
                ensure!(info.page_count > 0, "Empty PDF");
                return Ok(Self::Pdf(bytes, info));
            }
            let text = anydoc::to_markdown_bytes(&bytes, format)
                .context("Cannot convert this document to Markdown")?;
            ensure!(!text.trim().is_empty(), "Document has no extractable text");
            return Ok(Self::Markdown(text));
        }
        if image::guess_format(&bytes).is_ok()
            || Kind::from_name(&path.to_string_lossy()) == Some(Kind::Image)
                && !path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("svg"))
        {
            return Ok(Self::Image(image_url(&bytes)?));
        }
        let text =
            String::from_utf8(bytes).context("Unsupported binary format or invalid UTF-8")?;
        ensure!(!text.contains('\0'), "Unsupported binary format");
        Ok(Self::Text(text))
    }

    pub fn read(
        &self,
        offset: Option<usize>,
        limit: Option<usize>,
        pages: Option<&str>,
        check: impl Fn() -> Result<()>,
    ) -> Result<Output> {
        check()?;
        let pages = page_selection(matches!(self, Self::Pdf(..)), offset, pages);
        ensure!(
            pages.is_none() || matches!(self, Self::Pdf(..)),
            "pages is for PDFs only"
        );
        ensure!(
            offset.unwrap_or(0) == 0 && limit.unwrap_or(0) == 0
                || matches!(self, Self::Text(_) | Self::Markdown(_)),
            "offset and limit are for text. Use pages to select PDF pages."
        );
        match self {
            Self::Text(text) | Self::Markdown(text) => {
                let (start, count) = line_window(offset, limit);
                let mut out = String::new();
                let mut partial = false;
                let mut lines = text.lines().enumerate().skip(start - 1).peekable();
                ensure!(
                    lines.peek().is_some() || (start == 1 && text.is_empty()),
                    "Offset is beyond the end of the file"
                );
                if matches!(self, Self::Markdown(_)) {
                    out.push_str(
                        "[Converted to Markdown. Line numbers refer to this conversion.]\n",
                    );
                }
                for (i, line) in lines {
                    let n = i + 1;
                    let capped = out.len() + line.len() + 20 > MAX_RESULT;
                    if n - start >= count || capped {
                        partial = n - start < count || limit != Some(count);
                        if n == start {
                            let end = line.floor_char_boundary(MAX_RESULT - 256);
                            out.push_str(&format!(
                                "{n:>5}  {}\n[long line truncated, resume at offset={}]",
                                &line[..end],
                                n + 1
                            ));
                        } else {
                            out.push_str(&format!("[truncated, resume at offset={n}]"));
                        }
                        break;
                    }
                    out.push_str(&format!("{n:>5}  {line}\n"));
                }
                if partial {
                    out.push_str("\n[PARTIAL view. Read a smaller range with offset and limit before editing.]");
                }
                let mut result = Output::text(out);
                result.partial = partial;
                Ok(result)
            }
            Self::Image(data) => Ok(Output::new(vec![
                Part::Text("Image attached.".into()),
                Part::Image(data.clone()),
            ])),
            Self::Pdf(bytes, info) => pdf_output(bytes, info, pages, check),
        }
    }
}

pub fn pdf_summary(info: &PdfClassification) -> String {
    format!(
        "PDF {:?}, {} pages (confidence {:.0}%)",
        info.pdf_type,
        info.page_count,
        info.confidence * 100.
    )
}

pub(crate) fn page_range(pages: &str, total: u32) -> Result<std::ops::Range<u32>> {
    let parse = |s: &str| -> Result<u32> {
        let s = s.trim();
        ensure!(
            s.bytes().all(|c| c.is_ascii_digit()),
            "Specify one page or one range, e.g. 3 or 3-5"
        );
        s.parse().context("Invalid PDF page number")
    };
    let (first, last) = pages.split_once('-').unwrap_or((pages, pages));
    let (first, last) = (parse(first)?, parse(last)?);
    ensure!(
        first <= last && last.max(1) <= total,
        "Choose pages within 1-{total} (0 also selects the first page)"
    );
    // Accept 0, 0-0 and 0-N without shifting existing one-based endpoints.
    let (first, last) = (first.max(1), last.max(1));
    ensure!(
        last - first < PAGE_LIMIT,
        "Read at most {PAGE_LIMIT} pages per call"
    );
    Ok(first - 1..last)
}

fn pdf_output(
    bytes: &[u8],
    info: &PdfClassification,
    pages: Option<&str>,
    check: impl Fn() -> Result<()>,
) -> Result<Output> {
    let summary = pdf_summary(info);
    let range = match pages {
        Some(s) => page_range(s, info.page_count)?,
        None if info.page_count <= INLINE_PAGES => 0..info.page_count,
        None => {
            return Ok(Output::text(format!(
                "{summary}. Choose pages, for example pages=\"1-5\" (maximum {PAGE_LIMIT} per call). No pages read yet."
            )));
        }
    };
    let indices = range.collect::<Vec<_>>();
    // Both classify_pdf_mem and PageMarkdown.page use zero-based indices.
    // Do not use PagesExtractionResult.pages_needing_ocr (one-based) here.
    let text_pages = indices
        .iter()
        .copied()
        .filter(|index| !info.pages_needing_ocr.contains(index))
        .collect::<Vec<_>>();
    // Avoid a second parsing pass when every requested page is a scan.
    let extracted = if text_pages.is_empty() {
        None
    } else {
        pdf_inspector::extract_pages_markdown_mem(bytes, Some(&text_pages)).ok()
    };
    let mut parts = vec![Part::Text(summary)];
    check()?;
    let doc = mupdf::Document::from_bytes(bytes, "application/pdf")?;
    ensure!(
        doc.page_count()? as u32 == info.page_count,
        "Inconsistent PDF page count"
    );
    let mut size = 0;
    let per_page = (MAX_RESULT - 2048) / indices.len();
    for index in indices {
        check()?;
        let mut label = format!("Page {} of {}", index + 1, info.page_count);
        if let Some(result) = &extracted
            && let Some(page) = result.pages.iter().find(|page| page.page == index)
            && !page.needs_ocr
            && !page.markdown.trim().is_empty()
        {
            label.push('\n');
            label.push_str(&page.markdown[..page.markdown.floor_char_boundary(per_page)]);
            if page.markdown.len() > per_page {
                label.push_str("\n[Markdown truncated, see page image]");
            }
        } else {
            label.push_str(" [Read the page image. No reliable extracted text.]");
        }
        let page = doc.load_page(index as i32)?;
        let image = pdf::page_image(&page, 2048)
            .with_context(|| format!("Cannot render page {}", index + 1))?;
        let url = encode_image(image)?;
        size += url.len();
        ensure!(size <= MAX_IMAGES, PagesTooLarge);
        parts.push(Part::Text(label));
        parts.push(Part::Image(url));
    }
    Ok(Output::new(parts))
}

fn decode_image(bytes: &[u8]) -> Result<DynamicImage> {
    let mut reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
    let (w, h) = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()?
        .into_dimensions()?;
    ensure!(
        w > 0 && h > 0 && u64::from(w) * u64::from(h) <= 48_000_000,
        "Unsupported image dimensions"
    );
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(256 * 1024 * 1024);
    reader.limits(limits);
    Ok(reader.decode()?)
}

pub fn png(bytes: &[u8]) -> Result<Vec<u8>> {
    let mut out = Cursor::new(Vec::new());
    decode_image(bytes)?.write_to(&mut out, ImageFormat::Png)?;
    Ok(out.into_inner())
}

pub fn image_url(bytes: &[u8]) -> Result<String> {
    let image = decode_image(bytes)?;
    let (w, h) = image.dimensions();
    if w.max(h) > 2048 {
        return encode_image(image.resize(2048, 2048, image::imageops::FilterType::Triangle));
    }
    if bytes.len() <= 4 * 1024 * 1024 {
        let mime = match image::guess_format(bytes)? {
            ImageFormat::Png => "png",
            ImageFormat::Jpeg => "jpeg",
            // Send a single, non-animated frame to every provider.
            _ => return encode_image(image),
        };
        return Ok(format!(
            "data:image/{mime};base64,{}",
            STANDARD.encode(bytes)
        ));
    }
    encode_image(image)
}

fn encode_image(image: DynamicImage) -> Result<String> {
    let mut out = Cursor::new(Vec::new());
    image.write_to(&mut out, ImageFormat::Png)?;
    let mut data = out.into_inner();
    let mut mime = "png";
    if data.len() > 768 * 1024 {
        data.clear();
        // Preserve the contrast of transparent diagrams against a white page.
        let rgb = if image.color().has_alpha() {
            let mut background =
                image::RgbaImage::from_pixel(image.width(), image.height(), image::Rgba([255; 4]));
            image::imageops::overlay(&mut background, &image, 0, 0);
            DynamicImage::ImageRgba8(background).into_rgb8()
        } else {
            image.into_rgb8()
        };
        JpegEncoder::new_with_quality(&mut data, 88).encode_image(&rgb)?;
        mime = "jpeg";
    }
    ensure!(
        data.len() <= 10 * 1024 * 1024,
        "Converted image exceeds 10 MB"
    );
    Ok(format!(
        "data:image/{mime};base64,{}",
        STANDARD.encode(&data)
    ))
}

#[cfg(test)]
pub(crate) mod tests;
