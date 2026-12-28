use super::*;
use crate::{conversation::Attachment, project};
use pdf_inspector::PdfType;
use std::{fmt::Write, fs};

#[test]
fn documents_are_markdown_and_references_are_read_only() -> Result<()> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/documents");
    let test = tempfile::tempdir()?;
    for (source, variants) in [
        ("text.doc", "doc"),
        ("text.docx", "docx docm"),
        ("handmade-multimaster.ppt", "ppt pps pot"),
        ("pres.pptx", "pptx pptm ppsx ppsm"),
        ("sheet.xls", "xls"),
        ("handmade-sheet.xlsb", "xlsb"),
        ("sheet.xlsx", "xlsx xlsm"),
        ("text.odt", "odt"),
        ("sheet.ods", "ods"),
        ("pres.odp", "odp"),
        ("text.rtf", "rtf"),
        ("book.epub", "epub"),
        ("sheet.csv", "csv"),
    ] {
        let bytes = fs::read(dir.join(source))?;
        for ext in variants.split_whitespace() {
            let path = test.path().join(format!("file.{ext}"));
            fs::write(&path, &bytes)?;
            let kind = Kind::from_name(&path.to_string_lossy()).unwrap();
            assert_eq!(kind.is_text(), ext == "csv");
            assert_eq!(
                anydoc::Format::from_path(&path),
                anydoc::Format::from_path(Path::new(source))
            );
            let doc = Document::parse(&path, bytes.clone())?;
            let Document::Markdown(ref content) = doc else {
                panic!("Expected Markdown for {ext}")
            };
            assert!(!content.trim().is_empty(), "{ext}");
            assert!(
                doc.read(Some(1), Some(1), None, || Ok(()))?
                    .summary()
                    .contains("Markdown")
            );
        }
    }
    assert_eq!(project::scan(test.path())?.len(), 20);
    let ref_path = dir.join("encrypted--errors.odt");
    assert!(Document::parse(&ref_path, bytes(&ref_path)?).is_err());
    assert!(Document::parse(Path::new("bad.docx"), vec![0, 0, 0]).is_err());
    Ok(())
}

#[test]
fn text_and_images_are_bounded() -> Result<()> {
    let text = Document::parse(Path::new("viet.tex"), "một\nhai\nba".as_bytes().into())?;
    let out = text.read(Some(2), Some(1), None, || Ok(()))?.summary();
    assert!(out.contains("2  hai") && out.contains("offset=3") && !out.contains("một"));
    let first = text.read(Some(0), Some(1), None, || Ok(()))?;
    assert_eq!(
        first.summary(),
        "    1  một\n[truncated, resume at offset=2]"
    );
    assert!(!first.partial);
    assert_eq!(
        text.read(Some(0), Some(0), None, || Ok(()))?.parts,
        text.read(None, None, None, || Ok(()))?.parts
    );
    assert_eq!(
        text.read(Some(0), Some(1), Some("0"), || Ok(()))?.parts,
        first.parts
    );
    assert!(text.read(None, None, Some("1"), || Ok(())).is_err());
    for format in [
        ImageFormat::Bmp,
        ImageFormat::Png,
        ImageFormat::Jpeg,
        ImageFormat::Gif,
        ImageFormat::WebP,
        ImageFormat::Tiff,
    ] {
        let mut data = Cursor::new(Vec::new());
        DynamicImage::new_rgb8(4, 3).write_to(&mut data, format)?;
        let input = Document::parse(Path::new("image"), data.into_inner())?;
        let out = input.read(None, None, None, || Ok(()))?;
        assert!(matches!(&out.parts[1],Part::Image(url) if url.starts_with("data:image/")));
        assert!(!out.summary().contains("base64"));
    }
    Ok(())
}

// Synthetic PDF with identifiable pages. A full-page image, a page with one
// short stamp over an image, and several text operators exercise the detector.
pub(crate) fn sample_pdf(kinds: &str) -> Vec<u8> {
    let mut objects = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        format!("<< /Type /Pages /Kids [{}] /Count {} >>",
            (0..kinds.len()).map(|i|format!("{} 0 R",5+i*2)).collect::<Vec<_>>().join(" "),kinds.len()),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
        "<< /Type /XObject /Subtype /Image /Width 1 /Height 1 /ColorSpace /DeviceGray /BitsPerComponent 8 /Length 1 >>\nstream\nX\nendstream".to_string(),
    ];
    for (i, kind) in kinds.chars().enumerate() {
        let raster = if kind == 't' {
            ""
        } else {
            "/XObject << /Im1 4 0 R >>"
        };
        objects.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 360 540] /Resources << /Font << /F1 3 0 R >> {raster} >> /Contents {} 0 R >>",6+2*i));
        let mut stream = String::new();
        if kind != 't' {
            stream.push_str("q 360 0 0 540 0 0 cm /Im1 Do Q\n");
        }
        if kind == 'e' {
            stream.clear();
            stream.push_str("BT /F1 14 Tf 60 470 Td (f = a + b) Tj 0 -20 Td (g = c - d) Tj ET\n");
        }
        if kind == 'b' {
            stream.clear();
            stream.push_str("BT /F1 14 Tf 60 470 Td (Group) Tj 110 0 Td (N) Tj -110 -20 Td (A) Tj 110 0 Td (42) Tj ET\n");
        }
        if kind == 'i' {
            stream.push_str("BT /F1 9 Tf 10 120 Td (1) Tj ET\n");
        }
        if kind == 't' {
            writeln!(&mut stream, "BT /F1 14 Tf 12 450 Td (Prism reference {}) Tj 0 -20 Td (Page content for visual comparison.) Tj 0 -20 Td (Reliable native text in this document.) Tj 0 -20 Td (Test line on selected page.) Tj ET",i+1).unwrap();
        }
        writeln!(
            &mut stream,
            "q {} g 0 0 360 100 re f Q",
            (i + 1) as f32 / 20.
        )
        .unwrap();
        objects.push(format!(
            "<< /Length {} >>\nstream\n{stream}endstream",
            stream.len()
        ));
    }
    let mut data = String::from("%PDF-1.4\n");
    let mut index = format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
    for (i, obj) in objects.iter().enumerate() {
        writeln!(&mut index, "{:010} 00000 n ", data.len()).unwrap();
        writeln!(&mut data, "{} 0 obj\n{obj}\nendobj", i + 1).unwrap();
    }
    let offset = data.len();
    writeln!(
        &mut data,
        "{index}trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{offset}\n%%EOF",
        objects.len() + 1
    )
    .unwrap();
    data.into_bytes()
}

#[test]
fn classification_and_page_images() -> Result<()> {
    let file = Path::new("test.pdf");
    for (shape, expected) in [
        ("t", PdfType::TextBased),
        ("s", PdfType::Scanned),
        ("i", PdfType::ImageBased),
        ("ts", PdfType::Mixed),
    ] {
        let doc = Document::parse(file, sample_pdf(shape))?;
        let Document::Pdf(_, info) = &doc else {
            panic!("Expected PDF")
        };
        assert_eq!(info.pdf_type, expected, "{shape}");
        let out = doc.read(None, None, None, || Ok(()))?;
        assert_eq!(
            out.parts
                .iter()
                .filter(|p| matches!(p, Part::Image(_)))
                .count(),
            shape.len()
        );
        assert_eq!(
            out.summary().contains("Prism reference"),
            shape.contains('t')
        );
        assert!(!out.summary().contains("base64"));
    }
    Ok(())
}

#[test]
fn zero_selects_the_first_page_without_shifting_other_pages_or_images() -> Result<()> {
    let doc = Document::parse(Path::new("long.pdf"), sample_pdf(&"t".repeat(12)))?;
    assert_eq!(doc.read(None, None, None, || Ok(()))?.parts.len(), 1);
    for pages in ["", "-1", "1-0", "3-2", "2,4", "a", "13", "2-13", "1-2-3"] {
        assert!(
            doc.read(None, None, Some(pages), || Ok(())).is_err(),
            "{pages}"
        );
    }
    assert!(page_range("1-21", 50).is_err());
    assert!(page_range("0-21", 50).is_err());
    assert!(page_range("0", 0).is_err());
    assert_eq!(page_range("0-20", 50)?, 0..20);
    assert_eq!(page_range(" 0 - 3 ", 50)?, 0..3);
    assert_eq!(page_range("0-0", 50)?, 0..1);
    let first = doc.read(None, None, Some("0"), || Ok(()))?;
    for pages in [None, Some("0")] {
        assert_eq!(
            doc.read(Some(0), Some(0), pages, || Ok(()))?.parts,
            first.parts
        );
    }
    assert_eq!(
        first.parts,
        doc.read(None, None, Some("1"), || Ok(()))?.parts
    );
    assert!(first.summary().contains("Page 1 of 12"));
    assert!(first.summary().contains("Prism reference 1"));
    assert_eq!(page_range("31-50", 50)?, 30..50);
    assert_eq!(page_range("3", 50)?, 2..3);
    let out = doc.read(None, None, Some("3-5"), || Ok(()))?;
    assert_eq!(out.parts.len(), 7);
    for (i, pair) in out.parts[1..].as_chunks::<2>().0.iter().enumerate() {
        let page = i + 3;
        let [Part::Text(text), Part::Image(url)] = pair else {
            panic!("Missing page")
        };
        assert!(text.starts_with(&format!("Page {page} of 12")));
        assert!(text.contains(&format!("Prism reference {page}")), "{text}");
        let img = image::load_from_memory(&STANDARD.decode(url.split_once(',').unwrap().1)?)?;
        let gray = img.get_pixel(20, img.height() - 20)[0];
        assert!(
            gray.abs_diff((page * 255 / 20) as u8) < 4,
            "page {page} gray {gray}"
        );
    }
    Ok(())
}

#[test]
fn reference_is_scoped_to_the_original_file_and_live_session() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("private.pdf");
    fs::write(&file, sample_pdf(&"t".repeat(12)))?;
    let item = Attachment::file("private.pdf".into(), &file, None)?;
    let reference = item.reference.as_ref().unwrap();
    assert!(item.inline.is_empty());
    assert!(reference.open().is_ok());
    let archived = serde_json::to_string(&item)?;
    assert!(!archived.contains(&dir.path().to_string_lossy().to_string()));
    assert!(
        serde_json::from_str::<Attachment>(&archived)?
            .reference
            .is_none()
    );
    fs::write(&file, sample_pdf("s"))?;
    assert!(reference.open().is_err());
    let short = Attachment::file("$private.pdf".into(), &file, Some("private.pdf"))?;
    assert!(short.reference.is_none());
    assert!(short.inline.iter().any(|p| matches!(p, Part::Image(_))));
    assert!(!serde_json::to_string(&short)?.contains("base64"));
    Ok(())
}

#[test]
fn source_ranges_partial_views_and_cancellation_are_explicit() -> Result<()> {
    let f = Document::parse(
        Path::new("source.tex"),
        b"%PDF-1.7 is a comment\n\\foo{a}\n".to_vec(),
    )?;
    assert!(matches!(f, Document::Text(_)));
    assert!(f.read(Some(4), None, None, || Ok(())).is_err());
    let single = f.read(Some(2), Some(1), None, || Ok(()))?;
    assert!(!single.partial);
    assert!(single.summary().contains(r"\foo{a}"));
    let large = Document::Text("đ".repeat(MAX_RESULT));
    assert!(large.read(None, None, None, || Ok(()))?.partial);
    let converted = Document::Markdown("chapter\n".repeat(4001));
    for (limit, resume, partial) in [(0, 2001, true), (2000, 2001, false), (5000, 4001, true)] {
        let out = converted.read(Some(0), Some(limit), None, || Ok(()))?;
        assert_eq!(out.partial, partial);
        assert!(out.summary().contains("    1  chapter\n"));
        assert!(out.summary().contains(&format!("offset={resume}]")));
    }
    let doc = Document::parse(Path::new("two.pdf"), sample_pdf("st"))?;
    assert!(doc.read(Some(1), None, Some("1"), || Ok(())).is_err());
    let n = std::cell::Cell::new(0);
    let result = doc.read(None, None, Some("1-2"), || {
        n.set(n.get() + 1);
        ensure!(n.get() < 4, "Stopped");
        Ok(())
    });
    assert_eq!(result.unwrap_err().to_string(), "Stopped");
    Ok(())
}
