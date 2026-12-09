<h1 align="center">Swiftleaf PDF</h1>

<p align="center">A fast, native PDF reader built in Rust with GPUI.</p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-blue.svg" alt="License"></a>
  <img src="https://img.shields.io/badge/platform-macOS%20%7C%20Windows%20%7C%20Linux-lightgrey" alt="Platform">
  <img src="https://img.shields.io/badge/Rust-2024-orange" alt="Rust Edition">
  <a href="https://github.com/PotatoZhou/swiftleaf/pulls"><img src="https://img.shields.io/badge/PRs-welcome-brightgreen.svg" alt="PRs Welcome"></a>
</p>

<table>
  <tr>
    <td align="center"><img src="pics/light.png" alt="Swiftleaf reading a PDF in the light theme" width="460"></td>
    <td align="center"><img src="pics/dark.png" alt="Swiftleaf reading a PDF in the dark theme" width="460"></td>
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

The release archive contains one universal executable. Extract it into a stable location and launch it from the shell:

```sh
mkdir -p ~/.local/swiftleaf ~/.local/bin
tar -xzf swiftleaf-universal-apple-darwin.tar.gz -C ~/.local/swiftleaf
xattr -d com.apple.quarantine ~/.local/swiftleaf/swiftleaf 2>/dev/null || true
~/.local/swiftleaf/swiftleaf
```

To launch it by name from any directory, symlink the binary and put `~/.local/bin` on your `PATH`:

```sh
ln -sf ~/.local/swiftleaf/swiftleaf ~/.local/bin/swiftleaf
export PATH="$HOME/.local/bin:$PATH"
swiftleaf
```

Add the `export` line to `~/.zshrc` for future shells. The app runs in the foreground and keeps the terminal attached; append `>/dev/null 2>&1 &` if you want to close the terminal. The `xattr` step removes the quarantine flag macOS adds to downloaded unsigned binaries.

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
bash scripts/compare-readers.sh swiftleaf.csv scripts/readers.example.tsv comparison.csv
```

The wall-clock numbers below use three books built from the official Rust mdBook sources by [Rust eBooks](https://artur-sulej.github.io/rust-ebooks/). The PDFs are not vendored; fetch and measure them with:

```sh
mkdir -p target/rust-pdfs
for book in rust-book rust-reference rust-by-example; do
  curl -fL -o "target/rust-pdfs/$book.pdf" "https://artur-sulej.github.io/rust-ebooks/$book.pdf"
done
cargo build --release --example bench --example scroll_stress
for book in rust-book rust-reference rust-by-example; do
  cargo run --release --example bench -- "target/rust-pdfs/$book.pdf" --runs=5 --pages=0,1 --scroll-pages=100 --query=the --label="$book"
  cargo run --release --example scroll_stress -- "target/rust-pdfs/$book.pdf" --passes=1
done
```

`benches/pdf_pipeline.rs` measures document open, page render at three scales and full-text search over a generated 32-page PDF. `examples/bench.rs` emits CSV or JSON for cold open, render, thumbnail, search and a sequential scroll-render cadence. The cadence is a CPU-side proxy, not a GUI frame counter. `examples/scroll_stress.rs` walks every page once, reporting median, p95 and maximum render latency plus resident-memory growth so long-scroll leaks show up before a release.

Fill `scripts/readers.example.tsv` with measured values for other readers before publishing a cross-platform comparison; the script merges them with Swiftleaf numbers and never invents data. Pull requests run `scripts/check-bench-regression.sh` against the cached `main` criterion baseline and fail when any median regresses by more than 10%.

### Measured results

Release build on Windows 11, AMD Ryzen 5 5600 (6C/12T), 32 GB RAM. `examples/bench.rs` uses scale 1.333 and the median of five runs; `examples/scroll_stress.rs` renders every page once in document order. These are CPU-side measurements, not GUI frame counters.

| Document | Pages | Size | Cold open | First page | Scroll median | Scroll p95 | Full scroll | Search "the" | Peak RSS |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| The Rust Programming Language | 1020 | 4.7 MB | 7.2 ms | 6.8 ms | 2.86 ms | 4.55 ms | 333 pages/s | 1.92 s | 124 MB |
| The Rust Reference | 1141 | 4.8 MB | 7.9 ms | 3.1 ms | 2.27 ms | 3.96 ms | 426 pages/s | 2.09 s | 124 MB |
| Rust by Example | 460 | 2.3 MB | 4.3 ms | 5.9 ms | 1.96 ms | 3.13 ms | 487 pages/s | 0.61 s | 83 MB |

- No scroll frame in the 100-page samples exceeded 16 ms.
- Full one-pass scrolls rendered 1020, 1141 and 460 pages in 3.06 s, 2.68 s and 0.95 s respectively.
- Full-text search for "the" takes 1.9–2.1 s on the two 1000-page books, above the 1.5 s target in the PRD; this remains a known gap.
- The harness holds each PDF in memory, so the RSS figures include the document buffer.

## LaTeX editor

Press `ctrl-alt-t` to toggle the source editor, `ctrl-alt-o` to open a `.tex` file, `tab` for command completion and `ctrl-enter` to compile with `pdflatex`. Compile errors point to the source line. Forward and inverse search use normalised text matching rather than SyncTeX, so they work best when source text is present verbatim in the PDF. Dynamic plugin loading is not enabled; manifests in the plugins config directory are validated and listed in Settings.

## License

Apache-2.0. See [LICENSE](LICENSE).
