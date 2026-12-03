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

<p align="center">
  <img src="docs/screenshot.png" alt="Swiftleaf PDF main window">
</p>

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
- Adjustable interface font and size

## Install

### macOS

```sh
git clone https://github.com/PotatoZhou/swiftleaf.git
cd swiftleaf
cargo build --release
open target/release/Swiftleaf.app
```

### Windows

```powershell
git clone https://github.com/PotatoZhou/swiftleaf.git
cd swiftleaf
cargo build --release
.\target\release\swiftleaf.exe
```

Building from source on Windows requires the Visual Studio C++ build tools and the Windows 10 SDK.

### Linux

```sh
git clone https://github.com/PotatoZhou/swiftleaf.git
cd swiftleaf
cargo build --release
./target/release/swiftleaf
```

## Benchmark

The benchmark suite is not part of the current milestone. v0.1 performance targets and comparative results will be published here with the criterion suite and end-to-end scripts.

## License

Apache-2.0. See [LICENSE](LICENSE).
