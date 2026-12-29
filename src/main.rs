use anyhow::{ensure, Result};
use clap::{Args, Parser, Subcommand};
use rustrag::{context, generate, MiniLm, Store, Window};
use std::{io, path::PathBuf};

#[derive(Parser, Debug)]
#[command(
    version,
    about = "Index and search local text with FastEmbed and SQLite"
)]
struct Cli {
    #[arg(
        long,
        env = "RUSTRAG_DB",
        default_value = "rustrag.sqlite",
        global = true
    )]
    db: PathBuf,
    #[arg(
        long,
        env = "RUSTRAG_MODEL",
        default_value = "target/model",
        global = true
    )]
    model_dir: PathBuf,
    #[arg(
        long,
        env = "ORT_DYLIB_PATH",
        default_value = "target/runtime/onnxruntime/capi/onnxruntime.dll",
        global = true
    )]
    runtime: PathBuf,
    #[arg(long, env = "RUSTRAG_SIZE", default_value_t = 600, global = true)]
    size: usize,
    #[arg(long, env = "RUSTRAG_OVERLAP", default_value_t = 80, global = true)]
    overlap: usize,
    #[command(subcommand)]
    command: Command,
}
#[derive(Args, Debug)]
struct Query {
    question: String,
    /// Number of results (1-1000).
    #[arg(short, long, default_value_t = 5)]
    k: usize,
    /// Case-sensitive literal substring of the full source path.
    #[arg(long, default_value = "")]
    filter: String,
}
#[derive(Subcommand, Debug)]
enum Command {
    /// Create or validate a local SQLite index.
    Init,
    /// Index TXT and Markdown recursively, reporting rejected files.
    Ingest { directory: PathBuf },
    /// List indexed and failed documents.
    List,
    /// Show metadata for one document ID.
    Inspect { id: i64 },
    /// Rank matching chunks by cosine similarity.
    Search(Query),
    /// Show numbered context, optionally generating an answer with local Ollama.
    Ask {
        #[command(flatten)]
        query: Query,
        /// Model installed on localhost:11434, e.g. llama3.2.
        #[arg(long)]
        ollama: Option<String>,
    },
    /// Show effective paths and chunk settings.
    Config,
}
fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "warn".into()),
        )
        .with_writer(io::stderr)
        .init();
    let c = Cli::parse();
    if matches!(c.command, Command::Config) {
        println!("{c:#?}");
        return Ok(());
    }
    if !matches!(c.command, Command::Init) {
        ensure!(c.db.is_file(), "run init first for {}", c.db.display())
    }
    let mut store = Store::open(&c.db)?;
    let load = || MiniLm::load(&c.model_dir, &c.runtime);
    match &c.command {
        Command::Config => unreachable!(),
        Command::Init => println!("Ready: {}", c.db.display()),
        Command::Ingest { directory } => {
            let w = Window::new(c.size, c.overlap)?;
            let report = store.ingest(directory, w, &mut load()?)?;
            println!("{report:?}");
            ensure!(
                report.failed == 0,
                "{} file(s) failed, see list",
                report.failed
            );
        }
        Command::List | Command::Inspect { .. } => {
            let id = if let Command::Inspect { id } = c.command {
                Some(id)
            } else {
                None
            };
            let docs = store.documents(id)?;
            ensure!(id.is_none() || !docs.is_empty(), "unknown document");
            for d in docs {
                println!(
                    "{} {:?} {} bytes, {} chunks, indexed_at={} {}",
                    d.id, d.path, d.bytes, d.chunks, d.indexed_at, d.status
                )
            }
        }
        Command::Search(q) | Command::Ask { query: q, .. } => {
            let hits = store.search(&q.question, q.k, &q.filter, &mut load()?)?;
            if hits.is_empty() {
                println!("No matching chunks");
                return Ok(());
            }
            if let Command::Ask { ollama, .. } = &c.command {
                let (evidence, sources) = context(&hits, 6000);
                for (i, h) in sources.iter().enumerate() {
                    println!(
                        "[{}] {:?} {}..{} (chunk {})",
                        i + 1,
                        h.path,
                        h.start,
                        h.end,
                        h.id
                    )
                }
                if let Some(name) = ollama {
                    generate(name, &q.question, &evidence, &mut io::stdout().lock())?
                } else {
                    print!("{evidence}")
                }
            } else {
                for h in hits {
                    println!(
                        "{:.5} {:?} {}..{} (chunk {})\n{}",
                        h.score, h.path, h.start, h.end, h.id, h.text
                    )
                }
            }
        }
    }
    Ok(())
}
