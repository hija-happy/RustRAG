use std::{fs, process::Command};
use tempfile::tempdir;
#[test]
fn basic_cli() {
    let tmp = tempdir().unwrap();
    for action in ["--help", "config", "init", "init", "list"] {
        let result = Command::new(env!("CARGO_BIN_EXE_rustrag"))
            .current_dir(tmp.path())
            .args(["--db", "test.sqlite", action])
            .output()
            .unwrap();
        assert!(result.status.success(), "{result:?}");
    }
    assert!(tmp.path().join("test.sqlite").is_file());
}

#[test]
#[ignore = "requires local MiniLM files and ONNX Runtime"]
fn real_restart() {
    let tmp = tempdir().unwrap();
    let db = tmp.path().join("test.sqlite");
    let docs = tmp.path().join("docs");
    fs::create_dir_all(docs.join("nested")).unwrap();
    fs::write(
        docs.join("nested/rust.md"),
        "Rust ownership and borrowing provide memory safety without a garbage collector.",
    )
    .unwrap();
    fs::write(
        docs.join("fruit.txt"),
        "Oranges are citrus fruits used in juices.",
    )
    .unwrap();
    let run = |args: &[&str]| {
        let result = Command::new(env!("CARGO_BIN_EXE_rustrag"))
            .arg("--db")
            .arg(&db)
            .args(args)
            .output()
            .unwrap();
        assert!(result.status.success(), "{result:?}");
        let out = String::from_utf8(result.stdout).unwrap();
        println!("{args:?} {out}");
        out
    };
    run(&["init"]);
    let ingest = ["ingest", docs.to_str().unwrap()];
    assert!(run(&ingest).contains("indexed: 2"));
    assert!(run(&ingest).contains("unchanged: 2"));
    assert!(run(&["list"]).contains("fruit.txt"));
    assert!(run(&["inspect", "1"]).contains("1 chunks"));
    assert!(run(&["search", "memory safety in Rust", "-k", "1"]).contains("rust.md"));
    assert!(run(&["ask", "What are oranges?", "--filter", "fruit.txt"]).contains("[1] Oranges"));
}
