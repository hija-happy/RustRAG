# RustRAG architecture

One Rust 2021 package exports a library and a synchronous CLI. Application code has one indexing loop and one SQLite connection per Store. Calls into the tokenizer and CPU runtime may use internal threads. There is no background queue. A slow embedding batch stops further reads.

## Indexing

1. Store::ingest in src/index.rs walks a canonical root without following nested links. Each candidate gets an 8 MiB plus one byte read guard. Reject malformed UTF-8, NUL, and blank content. Strip leading BOMs, map CRLF and CR to LF and retain Markdown syntax.
2. Window::split in src/lib.rs returns borrowed slices with half-open Unicode scalar positions in normalized text. It prefers the last whitespace in the latter half of the possible advance. Overlap is strictly smaller than size. Each nonfinal step advances by at least one scalar. Near-total overlap is expensive and can greatly expand the database.
3. A SHA-256 fingerprint over raw bytes plus a version and chunk settings lets repeated ingestion skip inference. Canonical paths identify documents. Equal content under two names retains two source identities. No deleted-file detection or pruning runs.
4. MiniLm in src/provider.rs loads a local FastEmbed model with mean pooling. The provider trait allows alternate implementations and deterministic test fixtures. Asset hashes and output width pin the embedding space. Each batch contains up to 16 borrowed inputs. Verify cardinality, dimensions, finiteness and nonzero norms before writes.
5. An immediate transaction per changed file holds a writer lock during inference. This trades writer concurrency for rollback simplicity. On failure the transaction rolls back and the CLI reports an error. A separate status update marks the document failed. A previously successful snapshot remains searchable. Rebuild in a new database to remove stale content.

## SQLite contract

See [schema.sql](src/schema.sql). Store::open uses a transaction to initialize version 0 on an empty database, checks the application ID for version 1 and refuses unsupported versions. Foreign keys are enabled on each connection.

| Table | Key | Contents |
|---|---|---|
| model | singleton ID 1 | Provider identity and dimension |
| documents | integer ID, unique path | Raw byte count, fingerprint, latest status and last successful Unix timestamp |
| chunks | autoincrement ID, unique document and ordinal | Document FK, offsets, text, little-endian f32 vector BLOB |

The 384-dimensional vectors use 1,536 bytes per chunk before text, metadata and SQLite overhead. Chunk IDs survive an unchanged import. Replacements allocate new IDs.

## Retrieval and generation

Store::search uses a consistent read transaction, embeds a single query, applies SQLite instr to the path, and decodes each candidate into one reusable vector. Cosine accumulates in f64. A heap keeps the best K scores with ascending chunk ID as tie breaker. Text is fetched only for winners. For N scanned rows, M matches and dimension D, scoring and selection take O(M(D + log K)) after filtering. The filter itself scans paths. Working memory excludes SQLite pages, model weights and result text and is O(D + K). Document listing collects all metadata.

src/answer.rs builds numbered passages capped at 6,000 Unicode scalars, including labels. The final excerpt may be shortened. CLI citations retain full chunk ranges. Optional HTTP generation sends only question and numbered excerpts to loopback with a 180 second timeout. Each newline-delimited event is limited to 1 MiB. Errors and premature EOF propagate, even after partial output.

## Trust boundary

Use trusted DLLs, model files and database paths. The runtime library is executable code. SQLite stores plaintext. Protect files and terminal logs accordingly. Treat indexed material and model output as untrusted. A system prompt discourages following document instructions but cannot guarantee faithful answers or citations. Check the displayed sources.
