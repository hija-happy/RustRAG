use anyhow::Result;
use rustrag::{context, EmbeddingProvider, Store, Window};
use std::fs;
#[derive(Default)]
struct Fixture {
    calls: usize,
    broken: bool,
}
impl EmbeddingProvider for Fixture {
    fn identity(&self) -> &str {
        "fixture"
    }
    fn dimension(&self) -> usize {
        2
    }
    fn embed(&mut self, texts: &[&str]) -> Result<Vec<Vec<f32>>> {
        self.calls += 1;
        Ok(texts
            .iter()
            .map(|s| {
                if self.broken {
                    vec![1.]
                } else if s.contains("cat") {
                    vec![1., 0.]
                } else {
                    vec![0., 1.]
                }
            })
            .collect())
    }
}
#[test]
fn restart_and_rollback() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().join("texts");
    let sub = root.join("nested");
    fs::create_dir_all(&sub)?;
    let file = sub.join("a.MD");
    fs::write(&file, "\u{feff}cat\r\n猫")?;
    fs::write(root.join("b.txt"), "dog")?;
    fs::write(root.join("skip.csv"), "cat")?;
    fs::write(root.join("empty.txt"), "  ")?;
    fs::write(root.join("bad.txt"), [255])?;
    let db = tmp.path().join("test.db");
    let mut p = Fixture::default();
    let w = Window::new(32, 2)?;
    let mut s = Store::open(&db)?;
    let r = s.ingest(&root, w, &mut p)?;
    assert_eq!((r.indexed, r.failed, r.skipped), (2, 2, 1));
    assert_eq!(s.ingest(&root, w, &mut p)?.unchanged, 2);
    assert_eq!(p.calls, 2);
    drop(s);
    let mut s = Store::open(&db)?;
    let hits = s.search("cat", 2, "", &mut p)?;
    assert_eq!(hits[0].text, "cat\n猫");
    assert_eq!(hits[0].end, 5);
    assert!(hits[0].score > hits[1].score);
    assert_eq!(context(&hits, 7).0, "[1] ca\n");
    assert_eq!(s.search("cat", 1, "b.txt", &mut p)?[0].text, "dog");
    assert_eq!(s.search("cat", 1, "", &mut p)?[0].id, hits[0].id);
    fs::write(&file, "new content")?;
    p.broken = true;
    assert_eq!(s.ingest(&sub, w, &mut p)?.failed, 1);
    p.broken = false;
    assert_eq!(s.search("cat", 1, "", &mut p)?[0].id, hits[0].id);
    assert_eq!(s.ingest(&sub, w, &mut p)?.indexed, 1);
    assert_eq!(s.search("cat", 2, "a.MD", &mut p)?[0].text, "new content");
    assert_eq!(s.documents(None)?.len(), 4);
    Ok(())
}
#[test]
fn incompatible_schema() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let db = tmp.path().join("foreign.db");
    rusqlite::Connection::open(&db)?.execute_batch("PRAGMA user_version=77")?;
    assert!(Store::open(db).is_err());
    Ok(())
}

#[test]
fn batch_boundaries_and_corrupt_vectors() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let db = tmp.path().join("index.sqlite");
    fs::write(tmp.path().join("many.txt"), "a".repeat(35))?;
    let mut store = Store::open(&db)?;
    let mut provider = Fixture::default();
    store.ingest(tmp.path(), Window::new(2, 0)?, &mut provider)?;
    assert_eq!(provider.calls, 2);
    assert_eq!(store.documents(None)?[0].chunks, 18);
    let hits = store.search("dog", 3, "", &mut provider)?;
    assert_eq!(hits.iter().map(|h| h.start).collect::<Vec<_>>(), [0, 2, 4]);
    assert!(store.search("dog", 0, "", &mut provider).is_err());
    assert!(store.search(" ", 1, "", &mut provider).is_err());

    let db = rusqlite::Connection::open(db)?;
    db.execute("UPDATE chunks SET vector = zeroblob(3) WHERE ordinal=0", [])?;
    assert!(store.search("dog", 1, "", &mut provider).is_err());
    db.execute("UPDATE model SET name='other'", [])?;
    let calls = provider.calls;
    assert!(store.search("dog", 1, "", &mut provider).is_err());
    assert_eq!(provider.calls, calls);
    Ok(())
}
