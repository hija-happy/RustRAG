use crate::{cosine, EmbeddingProvider, Error, Window};
use anyhow::{ensure, Context, Result};
use rusqlite::{params, Connection, OptionalExtension};
use sha2::{Digest, Sha256};
use std::{cmp::Ordering, collections::BinaryHeap, fs::File, io::Read, path::Path};
use walkdir::WalkDir;

pub struct Store(Connection);
#[derive(Debug)]
pub struct Document {
    pub id: i64,
    pub path: String,
    pub bytes: i64,
    pub chunks: i64,
    pub status: String,
    pub indexed_at: i64,
}
#[derive(Default, Debug)]
pub struct Report {
    pub indexed: usize,
    pub unchanged: usize,
    pub skipped: usize,
    pub failed: usize,
}
#[derive(Debug)]
pub struct Hit {
    pub id: i64,
    pub path: String,
    pub start: i64,
    pub end: i64,
    pub text: String,
    pub score: f64,
}
struct Candidate(f64, i64);
// The least useful hit belongs at the top, with larger IDs evicted first on ties.
impl Ord for Candidate {
    fn cmp(&self, b: &Self) -> Ordering {
        b.0.total_cmp(&self.0).then(self.1.cmp(&b.1))
    }
}
impl PartialOrd for Candidate {
    fn partial_cmp(&self, b: &Self) -> Option<Ordering> {
        Some(self.cmp(b))
    }
}
impl PartialEq for Candidate {
    fn eq(&self, b: &Self) -> bool {
        self.cmp(b) == Ordering::Equal
    }
}
impl Eq for Candidate {}

impl Store {
    /// Initialize or reopen a versioned database. Reject unknown nonempty databases.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let mut db = Connection::open(path)?;
        db.execute_batch("PRAGMA foreign_keys=ON; PRAGMA cache_size=-4096;")?;
        let tx = db.transaction()?;
        let version: i64 = tx.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        match version {
            0 => {
                ensure!(
                    !tx.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master)", [], |r| r
                        .get::<_, bool>(0))?,
                    "unrecognized database"
                );
                tx.execute_batch(include_str!("schema.sql"))?;
            }
            1 => ensure!(
                tx.query_row("PRAGMA application_id", [], |r| r.get::<_, i64>(0))? == 1381122375,
                "foreign database"
            ),
            _ => anyhow::bail!("unsupported schema {version}"),
        }
        tx.commit()?;
        Ok(Self(db))
    }
    pub fn documents(&self, id: Option<i64>) -> Result<Vec<Document>> {
        let mut stmt = self.0.prepare(
            "SELECT d.id, path, bytes, (SELECT count(*) FROM chunks WHERE doc=d.id),
         status, indexed_at
  FROM documents d WHERE ?1 IS NULL OR d.id=?1 ORDER BY d.id",
        )?;
        let docs = stmt
            .query_map([id], |r| {
                Ok(Document {
                    id: r.get(0)?,
                    path: r.get(1)?,
                    bytes: r.get(2)?,
                    chunks: r.get(3)?,
                    status: r.get(4)?,
                    indexed_at: r.get(5)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(docs)
    }
    fn check(db: &Connection, p: &dyn EmbeddingProvider) -> Result<()> {
        ensure!(
            (1..=65536).contains(&p.dimension()) && !p.identity().is_empty(),
            Error::Model
        );
        let compatible: Option<bool> = db
            .query_row(
                "SELECT name=?1 AND dim=?2 FROM model",
                params![p.identity(), p.dimension() as i64],
                |r| r.get(0),
            )
            .optional()?;
        ensure!(compatible != Some(false), Error::Model);
        Ok(())
    }
    pub fn ingest(
        &mut self,
        root: &Path,
        w: Window,
        p: &mut dyn EmbeddingProvider,
    ) -> Result<Report> {
        ensure!(root.is_dir(), "expected directory {}", root.display());
        Self::check(&self.0, p)?;
        let mut report = Report::default();
        for entry in WalkDir::new(root.canonicalize()?).max_open(8) {
            let entry = match entry {
                Ok(e) => e,
                Err(e) => {
                    tracing::warn!(error=%e,"walk failed");
                    report.failed += 1;
                    continue;
                }
            };
            if entry.file_type().is_dir() {
                continue;
            }
            let file = entry.path();
            let ext = file
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if !entry.file_type().is_file() || !matches!(ext.as_str(), "txt" | "md" | "markdown") {
                report.skipped += 1;
                continue;
            }
            let Some(path) = file.to_str() else {
                tracing::warn!(?file, "non-Unicode path");
                report.failed += 1;
                continue;
            };
            match self.replace(path, w, p) {
                Ok(true) => {
                    report.indexed += 1;
                    tracing::info!(path, "indexed")
                }
                Ok(false) => report.unchanged += 1,
                Err(e) => {
                    report.failed += 1;
                    tracing::warn!(path,error=%format!("{e:#}"),"indexing failed");
                    self.0.execute(
                        "INSERT INTO documents(path,status) VALUES(?1,?2)
  ON CONFLICT(path) DO UPDATE SET status=excluded.status",
                        params![path, format!("failed: {e}")],
                    )?;
                }
            }
        }
        Ok(report)
    }
    fn replace(&mut self, path: &str, w: Window, p: &mut dyn EmbeddingProvider) -> Result<bool> {
        const LIMIT: u64 = 8 * 1024 * 1024;
        let mut raw = String::new();
        let bytes = File::open(path)?
            .take(LIMIT + 1)
            .read_to_string(&mut raw)
            .context("cannot read UTF-8 input")?;
        ensure!(bytes <= LIMIT as usize, "file exceeds 8 MiB");
        ensure!(!raw.contains('\0'), "binary file contains NUL");
        let text = raw
            .trim_start_matches('\u{feff}')
            .replace("\r\n", "\n")
            .replace('\r', "\n");
        ensure!(!text.trim().is_empty(), "empty file");
        let fingerprint = format!(
            "v1:{}:{}:{:x}",
            w.size,
            w.overlap,
            Sha256::digest(raw.as_bytes())
        );
        let tx = self
            .0
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        Self::check(&tx, p)?;
        if tx.execute(
            "UPDATE documents SET status='indexed' WHERE path=?1 AND fingerprint=?2",
            params![path, fingerprint],
        )? == 1
        {
            tx.commit()?;
            return Ok(false);
        }
        tx.execute(
            "INSERT OR IGNORE INTO model VALUES(1,?1,?2)",
            params![p.identity(), p.dimension() as i64],
        )?;
        let id: i64 = tx.query_row(
            "INSERT INTO documents(path,bytes,fingerprint,status,indexed_at)
  VALUES(?1,?2,?3,'indexed',unixepoch())
  ON CONFLICT(path) DO UPDATE SET
    bytes=excluded.bytes, fingerprint=excluded.fingerprint,
    status='indexed', indexed_at=excluded.indexed_at
  RETURNING id",
            params![path, i64::try_from(bytes)?, fingerprint],
            |r| r.get(0),
        )?;
        tx.execute("DELETE FROM chunks WHERE doc=?1", [id])?;
        {
            let mut insert = tx.prepare(
                "INSERT INTO chunks(doc,ordinal,start,end,text,vector) VALUES(?,?,?,?,?,?)",
            )?;
            let mut chunks = w.split(&text).enumerate();
            loop {
                let batch: Vec<_> = chunks.by_ref().take(16).collect();
                if batch.is_empty() {
                    break;
                }
                let inputs: Vec<_> = batch.iter().map(|(_, c)| c.text).collect();
                let vectors = p.embed(&inputs)?;
                ensure!(vectors.len() == batch.len(), Error::Vector);
                for ((i, c), v) in batch.into_iter().zip(vectors) {
                    ensure!(v.len() == p.dimension(), Error::Vector);
                    cosine(&v, &v)?;
                    let blob: Vec<u8> = v.into_iter().flat_map(f32::to_le_bytes).collect();
                    insert.execute(params![
                        id,
                        i as i64,
                        c.start as i64,
                        c.end as i64,
                        c.text,
                        blob
                    ])?;
                }
            }
        }
        tx.commit()?;
        Ok(true)
    }
    /// Exact top K over a consistent read snapshot. Filter is a literal path substring.
    pub fn search(
        &self,
        q: &str,
        k: usize,
        filter: &str,
        p: &mut dyn EmbeddingProvider,
    ) -> Result<Vec<Hit>> {
        ensure!(
            !q.trim().is_empty() && (1..=1000).contains(&k),
            "nonblank query and k in 1..=1000 required"
        );
        let tx = self.0.unchecked_transaction()?;
        Self::check(&tx, p)?;
        let mut query = p.embed(&[q])?;
        ensure!(
            query.len() == 1 && query[0].len() == p.dimension(),
            Error::Vector
        );
        let query = query.remove(0);
        cosine(&query, &query)?;
        let mut best = BinaryHeap::with_capacity(k + 1);
        {
            let mut stmt = tx.prepare(
                "SELECT c.id,vector FROM chunks c JOIN documents d ON d.id=c.doc
 WHERE instr(d.path,?1)>0",
            )?;
            let mut rows = stmt.query([filter])?;
            let mut v = Vec::with_capacity(query.len());
            while let Some(row) = rows.next()? {
                let blob = row.get_ref(1)?.as_blob()?;
                ensure!(blob.len() == query.len() * 4, Error::Vector);
                v.clear();
                v.extend(
                    blob.as_chunks::<4>()
                        .0
                        .iter()
                        .copied()
                        .map(f32::from_le_bytes),
                );
                best.push(Candidate(cosine(&query, &v)?, row.get(0)?));
                if best.len() > k {
                    best.pop();
                }
            }
        }
        let mut hits = Vec::with_capacity(best.len());
        {
            let mut fetch = tx.prepare(
                "SELECT path,start,end,text
   FROM chunks c JOIN documents d ON d.id=c.doc WHERE c.id=?",
            )?;
            for Candidate(score, id) in best.into_sorted_vec() {
                hits.push(fetch.query_row([id], |r| {
                    Ok(Hit {
                        id,
                        score,
                        path: r.get(0)?,
                        start: r.get(1)?,
                        end: r.get(2)?,
                        text: r.get(3)?,
                    })
                })?);
            }
        }
        tx.commit()?;
        Ok(hits)
    }
}
