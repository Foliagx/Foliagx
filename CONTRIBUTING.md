# Contributing

## Setup

Install the Rust 2024 toolchain. On Windows, install the Visual Studio C++ build tools, the Windows 10 SDK and CMake. GPUI is used from Zed's source because the published crate is stale and does not support standalone Windows applications.

```sh
cargo build
cargo test
```

## Development loop

GPUI has no live-reload support, so UI iteration runs on an auto rebuild-and-relaunch loop. Theme, vibrancy and recent-file state persist across restarts, so a relaunch reopens your last context. The window appears on the desktop on every save.

```sh
cargo install cargo-watch
cargo watch -x run
```

On Windows with the LLVM-MinGW toolchain, keep its `bin` directory first on `PATH` before running the loop.

## Code style

- Run `cargo fmt` and `cargo clippy -- -D warnings` before opening a pull request.
- Keep each source file under 800 lines.
- Do not write comments that restate code. Comment only non-obvious algorithms, upstream workarounds or performance invariants.
- Unsafe code requires a comment explaining why it is sound.
- Do not add PRDs, design notes or internal notes to the repository.

## Commits

Use Conventional Commits. Write in the imperative mood, lowercase first letter, no trailing period. One logical change per commit. Do not use `wip`, `fix bug` or `update` as messages. Do not add `Co-Authored-By`, `Generated with` or tool signatures.

Examples:

```text
perf(render): cache rasterized tiles across zoom levels
fix(scroll): clamp overscroll offset at document bounds
```

## Tests

Add tests for behavior changes. Benchmark scripts and raw data belong in `benches/` and the repository; analysis documents do not.
