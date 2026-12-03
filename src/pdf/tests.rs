use super::PdfDocument;

fn sample_pdf() -> Vec<u8> {
    let content = b"BT /F1 12 Tf 10 50 Td (Hello World) Tj ET\n";
    let objects: Vec<Vec<u8>> = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>".to_vec(),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec(),
        format!("<< /Length {} >>\nstream\n", content.len())
            .into_bytes()
            .into_iter()
            .chain(content.iter().copied())
            .chain(b"endstream".iter().copied())
            .collect(),
    ];

    let mut pdf = b"%PDF-1.4\n".to_vec();
    let mut offsets = vec![0usize];
    for (index, object) in objects.iter().enumerate() {
        offsets.push(pdf.len());
        pdf.extend_from_slice(format!("{} 0 obj\n", index + 1).as_bytes());
        pdf.extend_from_slice(object);
        pdf.extend_from_slice(b"\nendobj\n");
    }
    let xref = pdf.len();
    pdf.extend_from_slice(format!("xref\n0 {}\n", objects.len() + 1).as_bytes());
    pdf.extend_from_slice(b"0000000000 65535 f \n");
    for offset in offsets.iter().skip(1) {
        pdf.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    pdf.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objects.len() + 1
        )
        .as_bytes(),
    );
    pdf
}

#[test]
fn open_render_and_search() {
    let path = std::env::temp_dir().join("swiftleaf_smoke.pdf");
    std::fs::write(&path, sample_pdf()).unwrap();
    let doc = PdfDocument::open(&path, None).unwrap();
    assert_eq!(doc.page_count(), 1);
    assert!(!doc.is_encrypted());

    let rendered = doc.render_page(0, 2.0).unwrap();
    assert_eq!(
        rendered.pixels.len(),
        rendered.width as usize * rendered.height as usize * 4
    );

    let spans = doc.text_spans(0);
    assert!(!spans.is_empty(), "text layer should not be empty");
    let hits = doc.search("world");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].page, 0);
    assert_eq!(hits[0].start_char, 6);
    assert_eq!(hits[0].end_char, 11);
    assert!(!hits[0].rects.is_empty());
    std::fs::remove_file(path).ok();
}

#[test]
fn font_family_mapping() {
    use super::fonts::font_for_family;

    for family in ["plex-sans", "plex-serif", "jetbrains-mono"] {
        assert!(font_for_family(family).is_some(), "no font for {family}");
    }
    assert!(font_for_family("system").is_none());
    assert!(font_for_family("").is_none());
    assert!(font_for_family("unknown-value").is_none());
}

#[test]
fn repeated_renders_reuse_the_render_thread() {
    let path = std::env::temp_dir().join("swiftleaf_render_reuse.pdf");
    std::fs::write(&path, sample_pdf()).unwrap();
    let doc = PdfDocument::open(&path, None).unwrap();
    let expected = doc.render_page(0, 2.0).unwrap();
    for _ in 0..3 {
        let rendered = doc.render_page(0, 2.0).unwrap();
        assert_eq!(rendered, expected);
    }
    std::fs::remove_file(path).ok();
}

#[test]
fn render_rejects_invalid_requests() {
    let path = std::env::temp_dir().join("swiftleaf_render_invalid.pdf");
    std::fs::write(&path, sample_pdf()).unwrap();
    let doc = PdfDocument::open(&path, None).unwrap();
    assert!(
        doc.render_page(5, 1.0)
            .unwrap_err()
            .contains("out of range")
    );
    assert!(
        doc.render_page(0, 0.0)
            .unwrap_err()
            .contains("invalid render scale")
    );
    assert!(
        doc.render_page(0, f32::NAN)
            .unwrap_err()
            .contains("invalid render scale")
    );
    std::fs::remove_file(path).ok();
}
