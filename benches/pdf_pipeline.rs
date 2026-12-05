use std::hint::black_box;
use std::path::PathBuf;

use criterion::{Criterion, criterion_group, criterion_main};
use swiftleaf::pdf::PdfDocument;

fn fixture(pages: usize) -> Vec<u8> {
    let font_index = 3 + pages * 2;
    let mut objects: Vec<Vec<u8>> = Vec::with_capacity(font_index + 1);
    objects.push(b"<< /Type /Catalog /Pages 2 0 R >>".to_vec());

    let kids: Vec<String> = (0..pages).map(|i| format!("{} 0 R", 3 + i * 2)).collect();
    objects.push(
        format!(
            "<< /Type /Pages /Kids [{}] /Count {} >>",
            kids.join(" "),
            pages
        )
        .into_bytes(),
    );

    for index in 0..pages {
        objects.push(
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] /Resources << /Font << /F1 {} 0 R >> >> /Contents {} 0 R >>",
                font_index,
                4 + index * 2
            )
            .into_bytes(),
        );
        let content = b"BT /F1 12 Tf 10 50 Td (bench bench bench sample text) Tj ET\n";
        objects.push(
            format!("<< /Length {} >>\nstream\n", content.len())
                .into_bytes()
                .into_iter()
                .chain(content.iter().copied())
                .chain(b"endstream".iter().copied())
                .collect(),
        );
    }
    objects.push(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec());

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

fn fixture_path() -> PathBuf {
    let path = std::env::temp_dir().join("swiftleaf_bench_fixture.pdf");
    std::fs::write(&path, fixture(32)).expect("write benchmark fixture");
    path
}

fn open_document(c: &mut Criterion) {
    let path = fixture_path();
    c.bench_function("open/32_pages", |b| {
        b.iter(|| black_box(PdfDocument::open(&path, None).expect("open fixture")))
    });
}

fn render_page(c: &mut Criterion) {
    let path = fixture_path();
    let document = PdfDocument::open(&path, None).expect("open fixture");
    let mut group = c.benchmark_group("render");
    for scale in [0.25_f32, 1.333, 4.0] {
        group.bench_with_input(format!("scale_{scale}"), &scale, |b, &scale| {
            b.iter(|| black_box(document.render_page(0, scale).expect("render page")))
        });
    }
    group.finish();
}

fn search_document(c: &mut Criterion) {
    let path = fixture_path();
    let document = PdfDocument::open(&path, None).expect("open fixture");
    c.bench_function("search/32_pages", |b| {
        b.iter(|| black_box(document.search("bench")))
    });
}

criterion_group!(benches, open_document, render_page, search_document);
criterion_main!(benches);
