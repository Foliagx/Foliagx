use std::hint::black_box;
use std::path::PathBuf;
use std::time::Instant;

use swiftleaf::pdf::PdfDocument;

struct Config {
    path: PathBuf,
    passes: usize,
    scale: f32,
}

impl Config {
    fn parse() -> Self {
        let mut args = std::env::args_os().skip(1);
        let path = PathBuf::from(
            args.next()
                .expect("usage: scroll_stress <pdf-path> [options]"),
        );
        let mut config = Self {
            path,
            passes: 3,
            scale: 96.0 / 72.0,
        };
        let rest: Vec<String> = args.map(|arg| arg.to_string_lossy().into_owned()).collect();
        let mut index = 0;
        while index < rest.len() {
            let (flag, value) = match rest[index].split_once('=') {
                Some((flag, value)) => (flag.to_string(), Some(value.to_string())),
                None => (rest[index].clone(), None),
            };
            let mut next = || -> String {
                if let Some(value) = &value {
                    return value.clone();
                }
                index += 1;
                rest.get(index)
                    .cloned()
                    .unwrap_or_else(|| panic!("missing value for {flag}"))
            };
            match flag.as_str() {
                "--passes" => config.passes = next().parse().expect("passes must be a number"),
                "--scale" => config.scale = next().parse().expect("scale must be a number"),
                other => panic!("unknown option: {other}"),
            }
            index += 1;
        }
        config
    }
}

fn percentile(samples: &mut [f64], fraction: f64) -> f64 {
    samples.sort_by(|a, b| a.total_cmp(b));
    let index = ((samples.len() - 1) as f64 * fraction).round() as usize;
    samples[index] * 1000.0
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
    let document =
        PdfDocument::open(&config.path, None).expect("open pdf for the scroll stress test");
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
}
