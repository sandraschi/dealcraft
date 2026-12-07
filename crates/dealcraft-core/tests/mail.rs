#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use chrono::NaiveDate;
use dealcraft_core::{call_tool, Ctx};
use dealcraft_store::Crm;
use serde_json::{json, Value};
use std::path::Path;

fn ctx() -> Ctx {
    Ctx {
        crm: Crm::open_memory().unwrap(),
        actor: "user:joe.mocky".into(),
        today: NaiveDate::from_ymd_opt(2026, 12, 4),
        bus: None,
    }
}

fn ok(c: &mut Ctx, name: &str, args: Value) -> Value {
    call_tool(c, name, &args).unwrap_or_else(|e| panic!("{name} {args}: {e}"))
}

/// Contact hannes@mock-software.example with an open deal; returns (contact, deal).
fn seed(c: &mut Ctx) -> (i64, i64) {
    let org = ok(
        c,
        "deal_org_add",
        json!({ "name": "Mock Software GmbH", "domain": "mock-software.example" }),
    )["id"]
        .as_i64()
        .unwrap();
    let contact = ok(
        c,
        "deal_contact_add",
        json!({ "first_name": "Hannes", "last_name": "Mockinger", "email": "hannes@mock-software.example", "org_id": org }),
    )["id"]
        .as_i64()
        .unwrap();
    let deal = ok(
        c,
        "deal_add",
        json!({ "title": "Wartung 2027", "org_id": org, "contact_id": contact, "value": "3.000,00" }),
    )["id"]
        .as_i64()
        .unwrap();
    (contact, deal)
}

fn eml(id: Option<&str>, from: &str, to: &str, subject: &str) -> String {
    let mid = id
        .map(|i| format!("Message-ID: {i}\r\n"))
        .unwrap_or_default();
    format!(
        "{mid}From: {from}\r\nTo: {to}\r\nSubject: {subject}\r\nDate: Thu, 03 Dec 2026 10:00:00 +0100\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nHallo,\r\nbitte um Angebot.\r\n"
    )
}

fn write(dir: &Path, name: &str, body: &str) {
    std::fs::write(dir.join(name), body).unwrap();
}

#[test]
fn ingest_folder_counts() {
    let mut c = ctx();
    let (contact, deal) = seed(&mut c);
    let dir = tempfile::tempdir().unwrap();
    let m = eml(
        Some("<1@mock>"),
        "Hannes Mockinger <hannes@mock-software.example>",
        "joe@us.example",
        "Anfrage Wartung",
    );
    write(dir.path(), "a.eml", &m);
    write(dir.path(), "a-copy.eml", &m);
    write(
        dir.path(),
        "b.eml",
        &eml(
            Some("<2@mock>"),
            "x@other.example",
            "y@other.example",
            "Spam",
        ),
    );
    write(dir.path(), "c.eml", "");
    write(dir.path(), "notes.txt", "not a mail, ignored");
    let r = ok(
        &mut c,
        "deal_mail_ingest",
        json!({ "path": dir.path().to_str().unwrap() }),
    );
    assert_eq!(r["logged"], 1, "{r}");
    assert_eq!(r["duplicates"], 1, "{r}");
    assert_eq!(r["unmatched"], 1, "{r}");
    assert_eq!(r["failed"].as_array().unwrap().len(), 1, "{r}");
    let list = ok(&mut c, "deal_mail_list", json!({ "deal_id": deal }));
    assert_eq!(list[0]["subject"], "Anfrage Wartung");
    assert_eq!(list[0]["contact_id"], contact);
    assert_eq!(list[0]["direction"], "in");
}

#[test]
fn missing_message_id_still_dedupes() {
    let mut c = ctx();
    seed(&mut c);
    let dir = tempfile::tempdir().unwrap();
    let m = eml(
        None,
        "hannes@mock-software.example",
        "joe@us.example",
        "Ohne ID",
    );
    let f = dir.path().join("x.eml");
    std::fs::write(&f, &m).unwrap();
    let r1 = ok(
        &mut c,
        "deal_mail_ingest",
        json!({ "path": f.to_str().unwrap() }),
    );
    let r2 = ok(
        &mut c,
        "deal_mail_ingest",
        json!({ "path": f.to_str().unwrap() }),
    );
    assert_eq!(
        (r1["logged"].clone(), r2["duplicates"].clone()),
        (json!(1), json!(1))
    );
}

#[test]
fn ingest_maildir_cur_and_new() {
    let mut c = ctx();
    seed(&mut c);
    let dir = tempfile::tempdir().unwrap();
    for sub in ["cur", "new", "tmp"] {
        std::fs::create_dir(dir.path().join(sub)).unwrap();
    }
    write(
        &dir.path().join("cur"),
        "1700000000.1.host!2,S", /* ':' is a stream separator on NTFS; Windows maildirs use '!' */
        &eml(
            Some("<c@m>"),
            "hannes@mock-software.example",
            "joe@us.example",
            "cur",
        ),
    );
    write(
        &dir.path().join("new"),
        "1700000001.2.host",
        &eml(
            Some("<n@m>"),
            "joe@us.example",
            "hannes@mock-software.example",
            "new",
        ),
    );
    write(
        &dir.path().join("tmp"),
        "partial",
        &eml(
            Some("<t@m>"),
            "hannes@mock-software.example",
            "joe@us.example",
            "tmp",
        ),
    );
    let r = ok(
        &mut c,
        "deal_mail_ingest",
        json!({ "path": dir.path().to_str().unwrap() }),
    );
    assert_eq!(r["logged"], 2, "tmp/ is skipped: {r}");
}

#[test]
fn draft_writes_parseable_eml() {
    let mut c = ctx();
    let (contact, _) = seed(&mut c);
    ok(
        &mut c,
        "deal_company_set",
        json!({ "name": "Mocky Consulting OG", "email": "office@mocky.example" }),
    );
    let dir = tempfile::tempdir().unwrap();
    let att = dir.path().join("offer.pdf");
    std::fs::write(&att, b"%PDF-1.7 test").unwrap();
    let r = ok(
        &mut c,
        "deal_mail_draft",
        json!({ "contact_id": contact, "subject": "Termin Wartung", "body": "Grüß Gott,\npasst Dienstag?", "out_dir": dir.path().to_str().unwrap(), "attach": att.to_str().unwrap() }),
    );
    let path = r["path"].as_str().unwrap();
    assert!(path.ends_with(".eml"), "{path}");
    let raw = std::fs::read(path).unwrap();
    let msg = mail_parser::MessageParser::default().parse(&raw).unwrap();
    assert_eq!(msg.subject(), Some("Termin Wartung"));
    assert_eq!(
        msg.to().and_then(|a| a.first()).and_then(|a| a.address()),
        Some("hannes@mock-software.example")
    );
    assert_eq!(
        msg.from().and_then(|a| a.first()).and_then(|a| a.address()),
        Some("office@mocky.example")
    );
    assert!(msg.body_text(0).unwrap().contains("Dienstag"));
    assert_eq!(msg.attachments().count(), 1);
    assert_eq!(
        msg.attachments().next().and_then(|a| a.attachment_name()),
        Some("offer.pdf")
    );
    assert!(String::from_utf8_lossy(&raw).contains("X-Unsent: 1"));
}

#[test]
fn draft_needs_contact_email() {
    let mut c = ctx();
    let p = ok(
        &mut c,
        "deal_contact_add",
        json!({ "first_name": "Ohne", "last_name": "Mail" }),
    )["id"]
        .as_i64()
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let e = call_tool(
        &mut c,
        "deal_mail_draft",
        &json!({ "contact_id": p, "subject": "x", "body": "y", "out_dir": dir.path().to_str().unwrap() }),
    )
    .unwrap_err();
    assert!(e.contains("e-mail"), "{e}");
}

#[test]
fn quote_mail_draft_attaches_rendered_pdf() {
    let mut c = ctx();
    let (_, deal) = seed(&mut c);
    let q = ok(&mut c, "deal_quote_create", json!({ "deal_id": deal }));
    let id = q["id"].as_i64().unwrap();
    ok(
        &mut c,
        "deal_quote_line_add",
        json!({ "id": id, "version": q["version"], "description": "Wartung", "unit_price": "1.000,00" }),
    );
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("Q-2026-001-r1.pdf"), b"%PDF-1.7 test").unwrap();
    let r = ok(
        &mut c,
        "deal_quote_mail_draft",
        json!({ "id": id, "out_dir": dir.path().to_str().unwrap() }),
    );
    let raw = std::fs::read(r["path"].as_str().unwrap()).unwrap();
    let msg = mail_parser::MessageParser::default().parse(&raw).unwrap();
    assert_eq!(msg.subject(), Some("Angebot Q-2026-001"));
    assert!(
        msg.body_text(0).unwrap().contains("1.200,00"),
        "gross in body"
    );
    assert_eq!(msg.attachments().count(), 1);
}
