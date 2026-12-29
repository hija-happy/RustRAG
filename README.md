# RustRAG 0.1

Search a local folder of UTF-8 notes from Rust or the terminal. FastEmbed runs MiniLM on the CPU. SQLite keeps text, source positions and embeddings together. Search and evidence-only questions need no generation server.

## Try it from the package directory

After setup, run the following in PowerShell. The sample files are included.

```powershell
cargo build --locked
$rag = '.\target\debug\rustrag.exe'
& $rag --help
& $rag config
& $rag init
& $rag ingest examples/notes
& $rag list
& $rag inspect 1
& $rag search 'How does Rust protect memory?' -k 2
& $rag ask 'What protects my data?' --filter sqlite
& $rag ingest examples/notes
```

Each command starts a fresh process. Repeating ingestion reports unchanged files. Search returns cosine scores, source paths, normalized offsets and chunk IDs. Ask displays numbered evidence by default. With an existing Ollama server and installed local model, add e.g. `--ollama qwen2.5:0.5b` to ask. It streams an answer after printing sources. Verify generated references against the evidence.

## Setup on a fresh machine

Install stable Rust including Cargo and the native compiler for your target. SQLite builds from source. See [development](DEVELOPMENT.md) for the Windows GNU toolchain. The model and runtime are separate downloads. These commands use Windows x64 and Python 3.11 solely for extracting the CPU runtime wheel.

```powershell
python -m pip install --no-deps --target target/runtime onnxruntime==1.32.0
New-Item -ItemType Directory -Force target/model | Out-Null
foreach ($file in 'config.json','special_tokens_map.json','tokenizer.json','tokenizer_config.json','onnx/model.onnx') {
    $dest = Join-Path 'target/model' (Split-Path $file -Leaf)
    curl.exe -fSL "https://huggingface.co/sentence-transformers/all-MiniLM-L6-v2/resolve/main/$file" -o $dest
    if ($LASTEXITCODE -ne 0) { throw "Download failed for $file" }
}
```

Use the [MiniLM model card](https://huggingface.co/sentence-transformers/all-MiniLM-L6-v2) for model details. The ONNX weights are about 90 MB, with additional runtime and tokenizer storage. Allow extra RAM for loading weights, tokenization and batch inference. No GPU or Python process is required at runtime. An optional Ollama model adds its own disk and RAM requirements. Downloads can be provisioned separately on another machine. The program makes no model downloads. Keep trusted copies outside target if using cargo clean.

## Configuration

CLI flags override environment variables. Paths default to the current working directory.

| Flag | Environment | Default |
|---|---|---|
| --db | RUSTRAG_DB | rustrag.sqlite |
| --model-dir | RUSTRAG_MODEL | target/model |
| --runtime | ORT_DYLIB_PATH | target/runtime/onnxruntime/capi/onnxruntime.dll |
| --size | RUSTRAG_SIZE | 600 Unicode scalar values |
| --overlap | RUSTRAG_OVERLAP | 80 |
| -k | | 5 hits |
| --filter | | literal case-sensitive path substring, empty matches all |

Set RUST_LOG=info for per-file tracing on stderr. Use a size between 1 and 8192 and overlap between zero and size minus one. Small windows and high overlap increase indexing costs. Character counts differ from token counts. MiniLM truncates inputs beyond the tokenizer limit, so use smaller windows for token-dense text.

## Recovery and limits

- Ingest reads one file at a time up to 8 MiB. It reports invalid files and returns a failure exit code after processing healthy siblings. Correct errors and repeat. Unsupported extensions and nested symlinks are skipped.
- A failed replacement leaves the previous version searchable. Check list for failed status. Removed files remain in the index. To rebuild or change model files, choose a new database with --db, initialize it and reingest.
- Protect the database like the original files. It contains plaintext. Only the optional generation command sends excerpts to the local Ollama endpoint. Use a local model and a trusted server.

See [architecture](ARCHITECTURE.md) for algorithm costs, the schema and failure semantics.
