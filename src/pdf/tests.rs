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
fn metadata_edits_survive_save() {
    let path = std::env::temp_dir().join("swiftleaf_metadata.pdf");
    std::fs::write(&path, sample_pdf()).unwrap();
    let doc = PdfDocument::open(&path, None).unwrap();
    {
        let mut metadata = doc.metadata();
        metadata.title = "标题".into();
        metadata.author = "Zhou".into();
    }
    doc.mark_metadata_dirty();
    let bytes = doc.save_with_annotations().unwrap();
    let metadata = super::metadata::read(&bytes);
    assert_eq!(metadata.title, "标题");
    assert_eq!(metadata.author, "Zhou");
    assert_eq!(metadata.version, "PDF 1.4");
    std::fs::remove_file(path).ok();
}

#[test]
fn saved_annotations_render_in_exported_bytes() {
    use super::annotations::{Annotation, AnnotationKind, PdfRect};

    let path = std::env::temp_dir().join("swiftleaf_annotation_render.pdf");
    std::fs::write(&path, sample_pdf()).unwrap();
    let doc = PdfDocument::open(&path, None).unwrap();
    doc.annotations().lock().unwrap().add(Annotation::new(
        1,
        0,
        AnnotationKind::Rect,
        PdfRect::new(120.0, 60.0, 50.0, 20.0),
    ));
    let bytes = doc.save_with_annotations().unwrap();
    assert!(
        bytes.windows(7).any(|window| window == b"/Annots"),
        "saved bytes carry no annotation"
    );
    let rendered = super::render_bytes_with_annotations(bytes, 0, 1.0, None).unwrap();
    let pixel = |x: u32, y: u32| {
        let index = ((y * rendered.width + x) * 4) as usize;
        &rendered.pixels[index..index + 4]
    };
    let tinted = |x: u32, y: u32| {
        let p = pixel(x, y);
        p[0] != 255 || p[1] != 255 || p[2] != 255
    };
    let border = (118..=172)
        .flat_map(|x| (58..=82).map(move |y| (x, y)))
        .any(|(x, y)| tinted(x, y));
    assert!(border, "annotation border was not painted");
    assert!(
        !tinted(145, 70),
        "annotation interior should stay clear, got {:?}",
        pixel(145, 70)
    );
    assert!(tinted(12, 45), "page text was lost in the render");
    std::fs::remove_file(path).ok();
}

#[test]
fn renders_pages_from_multiple_threads() {
    let path = std::env::temp_dir().join("swiftleaf_render_parallel.pdf");
    std::fs::write(&path, sample_pdf()).unwrap();
    let doc = PdfDocument::open(&path, None).unwrap();
    let doc = std::sync::Arc::new(doc);
    let pages: Vec<_> = (0..4)
        .map(|index| {
            let doc = doc.clone();
            std::thread::spawn(move || {
                let rendered = doc.render_page(0, 1.0 + index as f32 * 0.5).unwrap();
                (rendered.width, rendered.height)
            })
        })
        .collect();
    for (expected_scale, handle) in pages.into_iter().enumerate() {
        let (width, height) = handle.join().unwrap();
        let scale = 1.0 + expected_scale as f32 * 0.5;
        assert!(width as f32 > 200.0 * scale - 2.0);
        assert!(height as f32 > 100.0 * scale - 2.0);
    }
    std::fs::remove_file(path).ok();
}

#[test]
fn cancellable_render_drops_pages_outside_the_focus_window() {
    let path = std::env::temp_dir().join("swiftleaf_render_cancel.pdf");
    std::fs::write(&path, sample_pdf()).unwrap();
    let doc = PdfDocument::open(&path, None).unwrap();
    doc.set_view_focus(1000);
    assert_eq!(doc.render_page_cancellable(0, 1.0).unwrap(), None);
    doc.set_view_focus(0);
    assert!(doc.render_page_cancellable(0, 1.0).unwrap().is_some());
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
fn reused_render_context_matches_fresh_renders() {
    use hayro::hayro_interpret::InterpreterSettings;
    use hayro::hayro_syntax::Pdf;
    use hayro::vello_cpu::color::palette::css::WHITE;
    use hayro::{PixmapSettings, RenderCache, RenderSettings, render};

    let bytes = sample_pdf();
    let pdf = Pdf::new(bytes).expect("sample pdf");
    let simple = render(
        &pdf.pages()[0],
        &RenderCache::new(),
        &InterpreterSettings::default(),
        &RenderSettings::default(),
        &PixmapSettings {
            x_scale: 1.5,
            y_scale: 1.5,
            bg_color: WHITE,
        },
    );
    let mut scratch = super::RenderScratch::new();
    for scale in [0.75_f32, 1.5, 2.0] {
        let expected = super::render_page_with(
            &pdf,
            &RenderCache::new(),
            &mut super::RenderScratch::new(),
            0,
            scale,
            None,
        )
        .unwrap();
        let actual =
            super::render_page_with(&pdf, &RenderCache::new(), &mut scratch, 0, scale, None)
                .unwrap();
        assert_eq!(actual, expected, "scratch reuse changed scale {scale}");
        if scale == 1.5 {
            assert_eq!(actual.width, u32::from(simple.width()));
            assert_eq!(actual.height, u32::from(simple.height()));
            assert_eq!(actual.pixels, simple.data_as_u8_slice());
        }
    }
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
