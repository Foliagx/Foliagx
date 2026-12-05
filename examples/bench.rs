use std::path::PathBuf;
use std::time::Instant;

use swiftleaf::pdf::PdfDocument;

struct Config {
    path: PathBuf,
    runs: usize,
    pages: Vec<usize>,
    scale: f32,
    query: String,
    label: String,
    scroll_pages: usize,
    json: bool,
}

impl Config {
    fn parse() -> Self {
        let mut args = std::env::args_os().skip(1);
        let path = PathBuf::from(args.next().expect("usage: bench <pdf-path> [options]"));
        let mut config = Self {
            path,
            runs: 5,
            pages: vec![0],
            scale: 96.0 / 72.0,
            query: "the".to_string(),
            label: "swiftleaf".to_string(),
            scroll_pages: 0,
            json: false,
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
                "--runs" => config.runs = next().parse().expect("runs must be a number"),
                "--pages" => {
                    config.pages = next()
                        .split(',')
                        .map(|page| page.trim().parse().expect("page must be a number"))
                        .collect()
                }
                "--scale" => config.scale = next().parse().expect("scale must be a number"),
                "--query" => config.query = next(),
                "--label" => config.label = next(),
                "--scroll-pages" => {
                    config.scroll_pages = next().parse().expect("scroll-pages must be a number")
                }
                "--json" => config.json = true,
                other => panic!("unknown option: {other}"),
            }
            index += 1;
        }
        config
    }
}

fn percentile(samples: &mut [f64], fraction: f64) -> u64 {
    samples.sort_by(|a, b| a.total_cmp(b));
    let index = ((samples.len() - 1) as f64 * fraction).round() as usize;
    (samples[index] * 1_000_000.0).round() as u64
}

fn emit(label: &str, metric: &str, samples: &mut [f64], json: bool) -> serde_json::Value {
    let row = serde_json::json!({
        "label": label,
        "metric": metric,
        "median_us": percentile(samples, 0.5),
        "p95_us": percentile(samples, 0.95),
        "samples": samples.len(),
    });
    if json {
        row
    } else {
        println!(
            "{},{},{},{}",
            row["label"].as_str().unwrap_or(label),
            row["metric"].as_str().unwrap_or(metric),
            row["median_us"],
            row["p95_us"]
        );
        serde_json::Value::Null
    }
}

fn main() {
    let config = Config::parse();
    let mut open = Vec::new();
    let mut search = Vec::new();
    let mut thumbnail = Vec::new();
    let mut renders: Vec<(usize, Vec<f64>)> =
        config.pages.iter().map(|&p| (p, Vec::new())).collect();
    let mut scroll = Vec::new();

    for _ in 0..config.runs {
        let start = Instant::now();
        let document = PdfDocument::open(&config.path, None).expect("open pdf");
        open.push(start.elapsed().as_secs_f64());

        for (index, samples) in &mut renders {
            let start = Instant::now();
            let _ = document
                .render_page(*index, config.scale)
                .expect("render page");
            samples.push(start.elapsed().as_secs_f64());
        }

        let start = Instant::now();
        let _ = document
            .render_page(0, 0.25 * config.scale)
            .expect("render thumbnail");
        thumbnail.push(start.elapsed().as_secs_f64());

        let start = Instant::now();
        let _ = document.search(&config.query);
        search.push(start.elapsed().as_secs_f64());

        for index in 0..config.scroll_pages.min(document.page_count()) {
            let start = Instant::now();
            let _ = document
                .render_page(index, config.scale)
                .expect("render scroll frame");
            scroll.push(start.elapsed().as_secs_f64());
        }
    }

    if !config.json {
        println!("label,metric,median_us,p95_us,samples");
    }
    let mut rows = Vec::new();
    rows.push(emit(&config.label, "open", &mut open, config.json));
    rows.push(emit(&config.label, "search", &mut search, config.json));
    rows.push(emit(
        &config.label,
        "thumbnail",
        &mut thumbnail,
        config.json,
    ));
    for (index, samples) in &mut renders {
        rows.push(emit(
            &config.label,
            &format!("render_page_{index}"),
            samples,
            config.json,
        ));
    }
    if !scroll.is_empty() {
        rows.push(emit(
            &config.label,
            "scroll_frame",
            &mut scroll,
            config.json,
        ));
        let over_budget = scroll.iter().filter(|sample| **sample > 1.0 / 60.0).count();
        let percent = over_budget as f64 / scroll.len() as f64 * 100.0;
        if config.json {
            rows.push(serde_json::json!({
                "label": config.label,
                "metric": "scroll_over_16ms_pct",
                "value": percent,
            }));
        } else {
            println!("{},scroll_over_16ms_pct,{},", config.label, percent as u64);
        }
    }
    if config.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&rows).expect("encode json")
        );
    }
}
