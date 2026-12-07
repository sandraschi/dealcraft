#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use dealcraft_store::{Crm, CrmError, SCHEMA_VERSION};

fn tmp() -> (tempfile::TempDir, std::path::PathBuf) {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("deal.db");
    (d, p)
}

#[test]
fn fresh_database_is_current() {
    let (_d, p) = tmp();
    let crm = Crm::open(&p).unwrap();
    assert_eq!(crm.schema_version().unwrap(), SCHEMA_VERSION);
    let mem = Crm::open_memory().unwrap();
    assert_eq!(mem.schema_version().unwrap(), SCHEMA_VERSION);
}

#[test]
fn newer_database_refused() {
    let (_d, p) = tmp();
    drop(Crm::open(&p).unwrap());
    let c = rusqlite::Connection::open(&p).unwrap();
    c.execute(
        "UPDATE meta SET value = '99' WHERE key = 'schema_version'",
        [],
    )
    .unwrap();
    drop(c);
    match Crm::open(&p) {
        Err(CrmError::Invalid(m)) => assert!(m.contains("newer"), "{m}"),
        Err(e) => panic!("expected Invalid, got {e:?}"),
        Ok(_) => panic!("expected Invalid, got Ok"),
    }
}

#[test]
fn checks_enforced() {
    let (_d, p) = tmp();
    drop(Crm::open(&p).unwrap());
    let c = rusqlite::Connection::open(&p).unwrap();
    let now = "2026-12-07T00:00:00Z";
    let bad = [
        format!("INSERT INTO contacts (first_name, last_name, source, lawful_basis, updated_by, created_at, updated_at) VALUES ('a','b','x','gossip','t','{now}','{now}')"),
        format!("INSERT INTO leads (title, source, lawful_basis, status, updated_by, created_at, updated_at) VALUES ('t','x','consent','lost','t','{now}','{now}')"),
        "INSERT INTO stages (pipeline_id, name, position, probability) VALUES (1, 'x', 99, 101)".to_string(),
        format!("INSERT INTO deals (title, pipeline_id, stage_id, value_cents, currency, status, updated_by, created_at, updated_at) VALUES ('t',1,1,-1,'EUR','open','t','{now}','{now}')"),
        format!("INSERT INTO deals (title, pipeline_id, stage_id, value_cents, currency, status, updated_by, created_at, updated_at) VALUES ('t',1,1,1,'EURO','open','t','{now}','{now}')"),
        format!("INSERT INTO deals (title, pipeline_id, stage_id, value_cents, currency, status, updated_by, created_at, updated_at) VALUES ('t',1,1,1,'EUR','maybe','t','{now}','{now}')"),
        format!("INSERT INTO activities (kind, subject, updated_by, created_at, updated_at) VALUES ('fax','s','t','{now}','{now}')"),
    ];
    for sql in &bad {
        assert!(c.execute(sql, []).is_err(), "should fail: {sql}");
    }
}

#[test]
fn backup_refuses_existing_file() {
    let (d, p) = tmp();
    let crm = Crm::open(&p).unwrap();
    let existing = d.path().join("exists.db");
    std::fs::write(&existing, b"x").unwrap();
    assert!(matches!(
        crm.backup_to(&existing),
        Err(CrmError::Invalid(_))
    ));
    let fresh = d.path().join("copy.db");
    crm.backup_to(&fresh).unwrap();
    assert_eq!(
        Crm::open(&fresh).unwrap().schema_version().unwrap(),
        dealcraft_store::SCHEMA_VERSION
    );
}
