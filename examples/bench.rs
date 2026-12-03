use std::time::Instant;

fn main() {
    let path = std::env::args_os().nth(1).expect("usage: bench <pdf-path>");
    let start = Instant::now();
    let document = swiftleaf::pdf::PdfDocument::open(&path, None).expect("open pdf");
    println!(
        "open: {:?} ({} pages)",
        start.elapsed(),
        document.page_count()
    );

    for index in [0usize, 1, 2, 5] {
        if index >= document.page_count() {
            continue;
        }
        let start = Instant::now();
        let page = document
            .render_page(index, 96.0 / 72.0)
            .expect("render page");
        println!(
            "page {index} render @1.33x: {:?} ({}x{})",
            start.elapsed(),
            page.width,
            page.height
        );
    }

    let start = Instant::now();
    let thumbnail = document
        .render_page(0, 0.25 * 96.0 / 72.0)
        .expect("render thumb");
    println!(
        "thumbnail render @0.33x: {:?} ({}x{})",
        start.elapsed(),
        thumbnail.width,
        thumbnail.height
    );
}
