use std::hint::black_box;
use std::path::PathBuf;
use std::time::Instant;

use swiftleaf::pdf::PdfDocument;

struct Config {
    path: Option<PathBuf>,
    passes: usize,
    scale: f32,
    synthetic: Option<usize>,
}

impl Config {
    fn parse() -> Self {
        let args: Vec<String> = std::env::args().skip(1).collect();
        let mut config = Self {
            path: None,
            passes: 3,
            scale: 96.0 / 72.0,
            synthetic: None,
        };
        let mut index = 0;
        while index < args.len() {
            let (flag, value) = match args[index].split_once('=') {
                Some((flag, value)) => (flag.to_string(), Some(value.to_string())),
                None => (args[index].clone(), None),
            };
            let mut next = || -> String {
                if let Some(value) = &value {
                    return value.clone();
                }
                index += 1;
                args.get(index)
                    .cloned()
                    .unwrap_or_else(|| panic!("missing value for {flag}"))
            };
            match flag.as_str() {
                "--passes" => config.passes = next().parse().expect("passes must be a number"),
                "--scale" => config.scale = next().parse().expect("scale must be a number"),
                "--synthetic" => {
                    config.synthetic =
                        Some(next().parse().expect("synthetic pages must be a number"))
                }
                other if other.starts_with("--") => panic!("unknown option: {other}"),
                _ => config.path = Some(PathBuf::from(&args[index])),
            }
            index += 1;
        }
        if config.path.is_none() && config.synthetic.is_none() {
            panic!(
                "usage: scroll_stress <pdf-path> [--passes=3] [--scale=1.33] | --synthetic=<pages>"
            );
        }
        config
    }
}

fn percentile(samples: &mut [f64], fraction: f64) -> f64 {
    samples.sort_by(|a, b| a.total_cmp(b));
    let index = ((samples.len() - 1) as f64 * fraction).round() as usize;
    samples[index] * 1000.0
}

fn synthetic_pdf(pages: usize) -> Vec<u8> {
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
    let content = b"BT /F1 12 Tf 10 50 Td (scroll stress sample text) Tj ET\n";
    for index in 0..pages {
        objects.push(
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] /Resources << /Font << /F1 {} 0 R >> >> /Contents {} 0 R >>",
                font_index,
                4 + index * 2
            )
            .into_bytes(),
        );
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

#[cfg(target_os = "windows")]
fn resident_bytes() -> Option<usize> {
    use std::mem::size_of;
    use windows_sys::Win32::System::ProcessStatus::{
        GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    let mut counters = unsafe { std::mem::zeroed::<PROCESS_MEMORY_COUNTERS>() };
    counters.cb = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
    let ok = unsafe {
        GetProcessMemoryInfo(
            GetCurrentProcess(),
            &mut counters,
            size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        )
    };
    (ok != 0).then_some(counters.WorkingSetSize)
}

#[cfg(not(target_os = "windows"))]
fn resident_bytes() -> Option<usize> {
    None
}

fn main() {
    let config = Config::parse();
    let mut temp_path = None;
    let path = if let Some(pages) = config.synthetic {
        let path = std::env::temp_dir().join(format!("swiftleaf_scroll_{pages}.pdf"));
        std::fs::write(&path, synthetic_pdf(pages)).expect("write synthetic fixture");
        temp_path = Some(path.clone());
        path
    } else {
        config.path.clone().expect("pdf path or --synthetic")
    };

    let document = PdfDocument::open(&path, None).expect("open pdf for the scroll stress test");
    let pages = document.page_count();
    assert!(pages > 0, "document has no pages");

    let baseline = resident_bytes();
    let mut samples = Vec::with_capacity(pages * config.passes);
    let mut peak = baseline;
    let started = Instant::now();

    for pass in 0..config.passes {
        let order: Box<dyn Iterator<Item = usize>> = if pass % 2 == 0 {
            Box::new(0..pages)
        } else {
            Box::new((0..pages).rev())
        };
        for index in order {
            let start = Instant::now();
            black_box(
                document
                    .render_page(index, config.scale)
                    .expect("render page"),
            );
            samples.push(start.elapsed().as_secs_f64());
            if let Some(bytes) = resident_bytes() {
                peak = Some(peak.map_or(bytes, |peak| peak.max(bytes)));
            }
        }
        println!(
            "pass {}/{}, elapsed {:.1}s",
            pass + 1,
            config.passes,
            started.elapsed().as_secs_f64()
        );
    }

    let total = started.elapsed().as_secs_f64();
    let median = percentile(&mut samples, 0.5);
    let p95 = percentile(&mut samples, 0.95);
    let max = percentile(&mut samples, 1.0);
    let final_rss = resident_bytes();

    println!(
        "pages={pages} passes={} scale={}",
        config.passes, config.scale
    );
    println!("renders={} total_s={total:.3}", samples.len());
    println!("median_ms={median:.2} p95_ms={p95:.2} max_ms={max:.2}");
    println!("pages_per_second={:.1}", samples.len() as f64 / total);

    if let (Some(baseline), Some(final_rss)) = (baseline, final_rss) {
        println!(
            "rss_start_mb={:.1} rss_peak_mb={:.1} rss_end_mb={:.1} rss_growth_mb={:.1}",
            baseline as f64 / 1e6,
            peak.unwrap_or(baseline) as f64 / 1e6,
            final_rss as f64 / 1e6,
            (final_rss as f64 - baseline as f64) / 1e6
        );
    }

    if let Some(path) = temp_path {
        std::fs::remove_file(path).ok();
    }
}
