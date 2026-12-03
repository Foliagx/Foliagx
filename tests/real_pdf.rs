use std::path::{Path, PathBuf};

use swiftleaf::pdf::{OpenError, PdfDocument};

fn sample_path() -> Option<PathBuf> {
    std::env::var_os("SWIFTLEAF_TEST_PDF").map(PathBuf::from)
}

#[test]
fn opens_and_renders_sample() {
    let Some(path) = sample_path() else {
        eprintln!("set SWIFTLEAF_TEST_PDF to run the real-file smoke test");
        return;
    };
    let document = PdfDocument::open(&path, None).expect("sample PDF should open");
    assert!(document.page_count() > 0);
    let page = document
        .render_page(0, 1.0)
        .expect("first page should render");
    assert_eq!(
        page.pixels.len(),
        page.width as usize * page.height as usize * 4
    );
    assert!(page.pixels.iter().any(|value| *value != 255));
}

#[test]
fn encrypted_samples_report_password_or_decryption_error() {
    let Some(directory) = std::env::var_os("SWIFTLEAF_TEST_PDF_DIR") else {
        eprintln!("set SWIFTLEAF_TEST_PDF_DIR to scan for encrypted samples");
        return;
    };
    let password = std::env::var("SWIFTLEAF_TEST_PASSWORD").ok();
    let mut checked = 0;
    let mut files: Vec<PathBuf> = std::fs::read_dir(Path::new(&directory))
        .expect("test directory should be readable")
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"))
        })
        .collect();
    files.sort();

    for path in files {
        let Ok(container) = lopdf::Document::load(&path) else {
            continue;
        };
        if !container.is_encrypted() {
            continue;
        }
        checked += 1;
        match PdfDocument::open(&path, None) {
            Err(OpenError::PasswordRequired) => {}
            other => panic!(
                "unexpected result for {}: {:?}",
                path.display(),
                other.err()
            ),
        }
        if let Some(password) = password.as_deref() {
            let document = PdfDocument::open(&path, Some(password)).unwrap_or_else(|error| {
                panic!("{} should open with password: {error}", path.display())
            });
            assert!(
                document.page_count() > 0,
                "{} should have pages",
                path.display()
            );
            let page = document.render_page(0, 1.0).unwrap_or_else(|error| {
                panic!("{} first page should render: {error}", path.display())
            });
            assert_eq!(
                page.pixels.len(),
                page.width as usize * page.height as usize * 4,
                "{} render output should be a full RGBA buffer",
                path.display()
            );
            assert!(
                !page.pixels.is_empty(),
                "{} render output should not be empty",
                path.display()
            );
        }
    }
    eprintln!("checked {checked} encrypted PDFs");
}
