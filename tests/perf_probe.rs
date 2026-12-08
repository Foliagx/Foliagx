use std::time::Instant;

use swiftleaf::pdf::PdfDocument;

#[test]
#[ignore]
fn probe_real_pdf() {
    let path = r"E:\dev\books\book\BoostedTree.pdf";
    let open = Instant::now();
    let doc = PdfDocument::open(path, None).expect("open");
    println!("open: {:?}, pages={}", open.elapsed(), doc.page_count());

    for scale in [0.5_f32, 1.0, 2.0, 3.0] {
        let start = Instant::now();
        let page = doc.render_page(0, scale).expect("render");
        println!(
            "render scale {scale}: {:?} -> {}x{}",
            start.elapsed(),
            page.width,
            page.height
        );
    }

    let start = Instant::now();
    std::thread::scope(|scope| {
        let mut handles = Vec::new();
        for index in 0..8 {
            let doc = &doc;
            handles.push(scope.spawn(move || {
                let t = Instant::now();
                let page = doc.render_page(index, 2.0).expect("render");
                (t.elapsed(), page.width, page.height)
            }));
        }
        for (i, handle) in handles.into_iter().enumerate() {
            println!("parallel {i}: {:?}", handle.join().unwrap());
        }
    });
    println!("parallel wall: {:?}", start.elapsed());

    let start = Instant::now();
    let _ = doc.search("boosted");
    println!("search: {:?}", start.elapsed());
}
