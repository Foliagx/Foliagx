<h1 align="center">Swiftleaf PDF</h1>

<p align="center">A fast, native PDF reader built in Rust with GPUI.</p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-blue.svg" alt="License"></a>
  <a href="https://github.com/PotatoZhou/swiftleaf/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/PotatoZhou/swiftleaf/ci.yml?branch=main" alt="Build Status"></a>
  <a href="https://github.com/PotatoZhou/swiftleaf/releases"><img src="https://img.shields.io/github/v/release/PotatoZhou/swiftleaf" alt="Release"></a>
  <a href="https://github.com/PotatoZhou/swiftleaf/releases"><img src="https://img.shields.io/github/downloads/PotatoZhou/swiftleaf/total" alt="Downloads"></a>
  <img src="https://img.shields.io/badge/platform-macOS%20%7C%20Windows%20%7C%20Linux-lightgrey" alt="Platform">
  <img src="https://img.shields.io/badge/Rust-2024-orange" alt="Rust Edition">
  <a href="https://github.com/PotatoZhou/swiftleaf/pulls"><img src="https://img.shields.io/badge/PRs-welcome-brightgreen.svg" alt="PRs Welcome"></a>
</p>

<table>
  <tr>
    <td align="center"><img src="pics/light.png" alt="Swiftleaf reading a PDF in the light theme" width="460"></td>
    <td align="center"><img src="pics/dark.png" alt="Swiftleaf reading a PDF in the dark theme" width="460"></td>
  </tr>
  <tr>
    <td align="center">Light</td>
    <td align="center">Dark</td>
  </tr>
</table>

## Features

- Native GPUI window, no browser kernel
- Pure Rust PDF rendering with hayro
- Password-protected PDF support
- Cursor-anchored zoom from 10% to 800%
- Continuous and single-page scrolling
- Cross-page text selection and copy
- Full-text search with highlights
- Outline navigation and on-demand thumbnails
- System print and recent files
- Dark, light and contrast themes
- Configurable animation and interface font
- LaTeX editor with syntax colours and folding
- Project include tracking and compile-log errors
- Text-based forward and inverse PDF search
- Command, symbol and citation completion

## Install

Download a release artifact for your platform. Every tagged release publishes a macOS universal binary, a Windows x64 installer and Linux AppImage/deb packages.

### macOS

```sh
tar -xzf swiftleaf-universal-apple-darwin.tar.gz
./swiftleaf
```

### Windows

Run `swiftleaf-0.1.0-x64-setup.exe`, or extract `swiftleaf.exe` from the release archive.

### Linux

```sh
chmod +x Swiftleaf-x86_64.AppImage
./Swiftleaf-x86_64.AppImage
```

or install the deb package:

```sh
sudo apt install ./swiftleaf_0.1.0_amd64.deb
```

### Build from source

```sh
git clone https://github.com/PotatoZhou/swiftleaf.git
cd swiftleaf
cargo build --release
./target/release/swiftleaf
```

Windows source builds need the Visual Studio C++ build tools and Windows 10 SDK.

## Benchmark

The suite is reproducible and ships with the repository:

```sh
cargo bench --bench pdf_pipeline -- --save-baseline local
cargo run --release --example bench -- /path/to/sample.pdf --runs=5 --pages=0,1 --scroll-pages=100
cargo run --release --example scroll_stress -- /path/to/large.pdf --passes=3
cargo run --release --example scroll_stress -- --synthetic=1000 --passes=2
bash scripts/compare-readers.sh swiftleaf.csv scripts/readers.example.tsv comparison.csv
```

`benches/pdf_pipeline.rs` measures document open, page render at three scales and full-text search over a generated 32-page PDF. `examples/bench.rs` emits CSV or JSON for cold open, render, thumbnail, search and a sequential scroll-render cadence. The cadence is a CPU-side proxy, not a GUI frame counter. `examples/scroll_stress.rs` walks every page forward and backward, reporting median, p95 and maximum render latency plus resident-memory growth so long-scroll leaks show up before a release.

Fill `scripts/readers.example.tsv` with measured values for Adobe Acrobat Reader, Skim and Okular before publishing a cross-platform comparison; pdf.js is already measured in the next section. The script merges them with Swiftleaf numbers and never invents data. Pull requests run `scripts/check-bench-regression.sh` against the cached `main` criterion baseline and fail when any median regresses by more than 10%.

### Measured results

Release build on Windows 11, AMD Ryzen 5 5600 (6C/12T), 32 GB RAM. Numbers below come from `examples/bench.rs` and `examples/scroll_stress.rs`; they are CPU-side render times, not a GUI frame counter.

| Document | Pages | Size | Open | First page | Render median | Render p95 | Peak RSS |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| BoostedTree.pdf | 41 | 1.4 MB | 8 ms | 4.9 ms | 3.2 ms | 6.0 ms | 49 MB |
| Bishop, Pattern Recognition | 703 | 9.8 MB | 84 ms | 2.4 ms | 3.9 ms | 6.1 ms | 153 MB |
| Text-heavy reference book | 414 | 83 MB | 140 ms | 11.8 ms | 8.8 ms | 10.7 ms | 201 MB |
| Synthetic stress document | 1000 | — | — | — | 0.24 ms | 0.36 ms | 33 MB |

- No scroll sample exceeded 16 ms in any run above.
- The 1000-page run rendered 2000 pages in 0.51 s (3910 pages/s) with 2.6 MB RSS growth, so memory stays flat across long scrolls.
- The 83 MB run starts near 192 MB RSS because the harness holds the whole file in memory; peak is 201 MB and growth over 828 renders is 8.5 MB.
- Full-text search over the 41-page sample takes 74 ms. A 703-page text-heavy book takes about 4 s, which is above the 1.5 s target in the PRD and is tracked as a known gap.

### Competitor comparison

pdf.js 4.10.38 was measured on the same PDFs, at the same 1.333 scale, rendering every page twice in Node with `@napi-rs/canvas`. Raw numbers live in `docs/benchmark-results.csv`; regenerate the charts with `node scripts/plot-benchmarks.mjs`. Node's garbage collector can hold canvas buffers longer than a browser tab would, so treat the pdf.js memory column as an upper bound; the render times are unaffected.

<p align="center">
  <img src="docs/benchmark-render.svg" alt="Median page render time: Swiftleaf vs pdf.js" width="780">
</p>

<p align="center">
  <img src="docs/benchmark-memory.svg" alt="Peak memory: Swiftleaf vs pdf.js" width="780">
</p>

| Document | Swiftleaf render | pdf.js render | Speed-up | Swiftleaf peak RSS | pdf.js peak RSS | Memory |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| BoostedTree, 41 pages, 1.4 MB | 3.20 ms | 9.87 ms | 3.1× | 49 MB | 160 MB | 3.2× less |
| Bishop, 703 pages, 9.8 MB | 3.91 ms | 17.90 ms | 4.6× | 153 MB | 558 MB | 3.7× less |
| Text-heavy book, 414 pages, 83 MB | 8.84 ms | 148.88 ms | 16.8× | 201 MB | 1530 MB | 7.6× less |

Adobe Acrobat Reader, Skim and Okular are not installed on this Windows machine, so they are not in the table. `scripts/readers.example.tsv` still holds the schema for adding those measurements from their native platforms.

## LaTeX editor

Press `ctrl-alt-t` to toggle the source editor, `ctrl-alt-o` to open a `.tex` file, `tab` for command completion and `ctrl-enter` to compile with `pdflatex`. Compile errors point to the source line. Forward and inverse search use normalised text matching rather than SyncTeX, so they work best when source text is present verbatim in the PDF. Dynamic plugin loading is not enabled; manifests in the plugins config directory are validated and listed in Settings.

## License

Apache-2.0. See [LICENSE](LICENSE).
