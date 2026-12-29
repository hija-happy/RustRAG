# Developing RustRAG

Rust 2021, single package. Keep Cargo.lock for CLI reproducibility. For the Windows GNU setup used here install x86_64-pc-windows-gnu Rust, 64-bit [LLVM-MinGW](https://github.com/mstorsjo/llvm-mingw/releases) UCRT and x86_64 GNU binutils from [WinLibs](https://winlibs.com/). The helper selects Clang for SQLite, Rust's bundled GCC linker and dlltool, and the 64-bit GNU assembler. Environment changes last only for the shell. After changing import tools, rebuild cached Windows bindings with `cargo clean -p windows-sys -p getrandom -p windows-link`. A full cargo clean would also remove any locally provisioned model files under target.

```powershell
. .\windows-gnu.ps1 -LlvmBin 'C:\tools\llvm-mingw\bin' -GnuBin 'C:\tools\mingw64\bin'
cargo fmt --check
cargo check --locked
cargo clippy --all-targets -- -D warnings
cargo test --locked
cargo test --test cli real_restart -- --ignored --nocapture
cargo bench --bench core
cargo doc --no-deps
```

The ignored test requires the [runtime and model](README.md). It uses temp files and real CLI processes. Ordinary tests include a deterministic provider for ranking, invalid dimensions, rollback and idempotence. The benchmark repeats chunk traversal and 384-dimensional cosine three times. It excludes model inference, database I/O and process startup. Measure the same workload and machine before changing concurrency.

## Library example

```rust
use rustrag::{MiniLm, Store, Window};
use std::path::Path;

fn main() -> anyhow::Result<()> {
    let mut model = MiniLm::load(Path::new("target/model"),
        Path::new("target/runtime/onnxruntime/capi/onnxruntime.dll"))?;
    let mut store = Store::open("notes.sqlite")?;
    let report = store.ingest(Path::new("examples/notes"), Window::new(600, 80)?, &mut model)?;
    anyhow::ensure!(report.failed == 0, "failed inputs");
    for hit in store.search("memory safety", 3, "", &mut model)? {
        println!("{} {}", hit.score, hit.path);
    }
    Ok(())
}
```

## Dependencies

Clap parses arguments and environment defaults. Walkdir traverses directories. SHA-2 fingerprints assets and sources. FastEmbed performs tokenization and embedding while ort loads the CPU runtime dynamically. Rusqlite bundles SQLite. Ureq and serde_json handle local Ollama HTTP and JSON events. Thiserror names domain failures and anyhow propagates context. Tracing and tracing-subscriber emit diagnostics. Tempfile isolates tests.

Keep the provider identity stable for equivalent vectors and change it whenever embedding semantics change. Test schema migrations against existing databases and refuse unknown versions. See [architecture](ARCHITECTURE.md).

## Windows validation notes

The development machine used Rust 1.101.0, LLVM-MinGW 20261215 UCRT, WinLibs x64 GNU assembler 2.47.20260726 and ONNX Runtime 1.32.0. The wrong import tool combination produced binaries that linked but crashed at startup with 0xc0000005. Check the resolved paths of dlltool and as before rebuilding. The first should be Rust's self-contained tool and the second should be the x64 GNU assembler. For cached optimized binaries also run `cargo clean --release -p windows-sys -p getrandom -p windows-link`.

The optimized microbenchmark produced the following three samples during development. These are local observations on a shared machine, without a controlled CPU load.

| Operation | Run 1 | Run 2 | Run 3 |
|---|---:|---:|---:|
| Chunk traversal, MiB/s | 62.0 | 94.1 | 74.4 |
| Cosine, ns per 384-dimensional pair | 2818 | 2183 | 1930 |
