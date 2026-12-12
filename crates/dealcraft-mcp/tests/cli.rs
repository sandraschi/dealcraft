#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use serde_json::Value;
use std::io::Write;
use std::process::{Command, Stdio};

fn bin() -> Command {
    // Never write test events into the real craft bus.
    let mut c = Command::new(env!("CARGO_BIN_EXE_dealcraft"));
    c.env("DEALCRAFT_BUS", "off");
    c
}

fn run_json(db: &std::path::Path, args: &[&str]) -> Value {
    let out = bin()
        .arg("--db")
        .arg(db)
        .arg("--json")
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|e| panic!("{args:?}: {e}: {}", String::from_utf8_lossy(&out.stdout)))
}

#[test]
fn mcp_probe() {
    let d = tempfile::tempdir().unwrap();
    let mut child = bin()
        .arg("--db")
        .arg(d.path().join("p.db"))
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    {
        let stdin = child.stdin.as_mut().unwrap();
        writeln!(
            stdin,
            r#"{{"jsonrpc":"2.0","id":1,"method":"initialize","params":{{}}}}"#
        )
        .unwrap();
        writeln!(
            stdin,
            r#"{{"jsonrpc":"2.0","method":"notifications/initialized"}}"#
        )
        .unwrap();
        writeln!(stdin, r#"{{"jsonrpc":"2.0","id":2,"method":"tools/list"}}"#).unwrap();
        writeln!(stdin, r#"{{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{{"name":"deal_status","arguments":{{}}}}}}"#).unwrap();
    }
    drop(child.stdin.take());
    let out = child.wait_with_output().unwrap();
    let text = String::from_utf8(out.stdout).unwrap();
    let lines: Vec<Value> = text
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines.len(), 3, "{text}");
    assert_eq!(lines[0]["result"]["serverInfo"]["name"], "dealcraft");
    assert_eq!(
        lines[1]["result"]["tools"].as_array().unwrap().len(),
        dealcraft_core::tools().len()
    );
    assert_eq!(lines[2]["result"]["isError"], false);
}

#[test]
fn cli_json_parity() {
    let d = tempfile::tempdir().unwrap();
    let a = run_json(
        &d.path().join("a.db"),
        &["deal-add", "Mock deal", "--value", "1.000,00"],
    );
    let b = run_json(
        &d.path().join("b.db"),
        &[
            "call",
            "deal_add",
            "--args",
            r#"{"title":"Mock deal","value":"1.000,00"}"#,
        ],
    );
    assert_eq!(a, b);
    assert_eq!(a["value_cents"], 100_000);
    let db = d.path().join("a.db");
    let board = run_json(&db, &["board"]);
    assert_eq!(board["columns"][0]["deals"][0]["title"], "Mock deal");
    let id = a["id"].as_i64().unwrap().to_string();
    let stage = board["columns"][1]["stage"]["id"]
        .as_i64()
        .unwrap()
        .to_string();
    let moved = run_json(&db, &["move", &id, &stage, "--version", "1"]);
    assert_eq!(moved["version"], 2);
    let won = run_json(&db, &["win", &id, "--version", "2"]);
    assert_eq!(won["status"], "won");
    // A stale version is refused with a readable message and a failing exit code.
    let out = bin()
        .arg("--db")
        .arg(&db)
        .args(["lose", &id, "--reason", "late", "--version", "1"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("changed by"));
}

#[test]
fn tools_doc_is_current() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/TOOLS.md");
    let committed = std::fs::read_to_string(&path).unwrap_or_default();
    let generated = craft_biz::mcp::tools_markdown(dealcraft_core::APP, &dealcraft_core::tools());
    assert!(
        craft_biz::mcp::docs_in_sync(&committed, &generated),
        "docs/TOOLS.md is stale: run `just docs`"
    );
}

#[test]
fn serve_smoke_passes() {
    let d = tempfile::tempdir().unwrap();
    let out = bin()
        .arg("--db")
        .arg(d.path().join("s.db"))
        .args(["serve", "--smoke"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["ok"], true, "{v}");
}

#[test]
fn server_without_login_says_so() {
    let d = tempfile::tempdir().unwrap();
    let out = bin()
        .arg("--db")
        .arg(d.path().join("s.db"))
        .args(["--server", "http://127.0.0.1:1", "status"])
        .env("DEALCRAFT_TOKEN", "")
        .output()
        .unwrap();
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    if cfg!(windows) {
        assert!(err.contains("dealcraft login"), "{err}");
    } else {
        // craft-host saves tokens only in the Windows Credential Manager so far
        // (docs/gaps.md). Elsewhere the CLI must say that, not pretend a login would help.
        assert!(
            err.contains("only wired for Windows Credential Manager"),
            "{err}"
        );
    }
}

#[test]
fn server_offline_exit_code_3() {
    let d = tempfile::tempdir().unwrap();
    let out = bin()
        .arg("--db")
        .arg(d.path().join("s.db"))
        .args(["--server", "http://127.0.0.1:9", "status"])
        .env("DEALCRAFT_TOKEN", format!("ch_{}", "a".repeat(64)))
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(3),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(String::from_utf8_lossy(&out.stderr).contains("not reachable"));
}

#[test]
fn quote_cli_roundtrip() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("q.db");
    let d = run_json(&db, &["deal-add", "Wartung", "--value", "1.000,00"]);
    let deal = d["id"].to_string();
    let q = run_json(&db, &["quote-add", &deal]);
    assert_eq!(q["number"].as_str().unwrap().len(), "Q-2026-001".len());
    let id = q["id"].to_string();
    let q = run_json(
        &db,
        &[
            "quote-line",
            &id,
            "--version",
            "1",
            "Wartung",
            "--qty",
            "2",
            "--price",
            "500,00",
        ],
    );
    assert_eq!(q["totals"]["gross_cents"], 120_000);
    let q = run_json(&db, &["quote-send", &id, "--version", "2"]);
    assert_eq!(q["status"], "sent");
    let q = run_json(&db, &["quote-accept", &id, "--version", "3"]);
    assert_eq!(q["status"], "accepted");
    assert_eq!(q["bus"], "off");
    let list = run_json(&db, &["quotes", "--deal", &deal]);
    assert_eq!(list.as_array().unwrap().len(), 1);
    let shown = run_json(&db, &["quote", &id]);
    assert_eq!(shown["deal_title"], "Wartung");
    let out = dir.path().join("out");
    let r = run_json(
        &db,
        &["quote-pdf", &id, "--out", out.to_str().unwrap(), "--typ"],
    );
    assert!(std::path::Path::new(r["typ"].as_str().unwrap()).exists());
    assert_eq!(run_json(&db, &["inbox"])["bus"], "off");
    assert_eq!(run_json(&db, &["outbox"]), serde_json::json!([]));
    let mails = dir.path().join("mails");
    std::fs::create_dir(&mails).unwrap();
    let r = run_json(&db, &["mail-ingest", mails.to_str().unwrap()]);
    assert_eq!(r["logged"], 0);
}
