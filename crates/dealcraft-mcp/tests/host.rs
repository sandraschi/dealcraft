#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use craft_host::client::{CommandSink, RemoteSink, SinkError};
use craft_host::{bootstrap_owner, serve, HostConfig, ServerHandle};
use dealcraft_core::{Ctx, DealHost};
use dealcraft_store::Crm;
use serde_json::{json, Value};
use std::time::{Duration, Instant};

struct Team {
    _handle: ServerHandle,
    url: String,
    owner: String,
    dir: tempfile::TempDir,
}

impl Team {
    fn start() -> Team {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("deal.db");
        let users_db = dir.path().join("deal.users.db");
        let owner = bootstrap_owner(&users_db, "joe.mocky").unwrap().unwrap();
        let host = DealHost {
            ctx: Ctx {
                crm: Crm::open(&db).unwrap(),
                actor: "system".into(),
                today: None,
                bus: None,
            },
            serving: true,
        };
        let handle = serve(
            host,
            HostConfig {
                bind: "127.0.0.1:0".parse().unwrap(),
                users_db,
                data_dir: dir.path().join("host"),
            },
        )
        .unwrap();
        let url = format!("http://{}", handle.local_addr);
        Team {
            _handle: handle,
            url,
            owner,
            dir,
        }
    }

    fn sink(&self, token: &str) -> RemoteSink {
        RemoteSink::new(&self.url, token).unwrap()
    }

    fn user(&self, name: &str, role: &str) -> RemoteSink {
        let r = self
            .sink(&self.owner)
            .call("host_user_create", &json!({ "name": name, "role": role }))
            .unwrap();
        self.sink(r["token"].as_str().unwrap())
    }
}

#[test]
fn smoke_passes() {
    let r = craft_host::smoke(DealHost::new_memory().unwrap()).unwrap();
    assert_eq!(r["ok"], true, "{r}");
}

#[test]
fn two_members_conflict_on_move() {
    let t = Team::start();
    let mut alice = t.user("alice", "member");
    let mut bob = t.user("bob", "member");
    let d = alice
        .call("deal_add", &json!({ "title": "Mock deal" }))
        .unwrap();
    let stages = alice.call("deal_pipeline_list", &json!({})).unwrap()[0]["stages"].clone();
    let id = d["id"].clone();
    alice
        .call(
            "deal_move",
            &json!({ "id": id, "version": 1, "stage_id": stages[1]["id"] }),
        )
        .unwrap();
    match bob.call(
        "deal_move",
        &json!({ "id": id, "version": 1, "stage_id": stages[2]["id"] }),
    ) {
        Err(SinkError::Conflict(c)) => {
            assert_eq!(c.changed_by, "user:alice");
            assert_eq!(c.current["version"], 2);
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn viewer_cannot_write() {
    let t = Team::start();
    let mut vera = t.user("vera", "viewer");
    assert!(vera.call("deal_board", &json!({})).is_ok());
    assert!(matches!(
        vera.call("deal_add", &json!({ "title": "x" })),
        Err(SinkError::Forbidden)
    ));
}

#[test]
fn owner_is_member_handle() {
    let t = Team::start();
    let mut bob = t.user("bob", "member");
    let d = bob
        .call("deal_add", &json!({ "title": "Bob's deal" }))
        .unwrap();
    assert_eq!(d["owner"], "bob");
    let w = bob.call("deal_my_work", &json!({})).unwrap();
    assert_eq!(w["owner"], "bob");
    assert_eq!(w["open_deals"][0]["title"], "Bob's deal");
}

#[test]
fn history_feed_wakes() {
    let t = Team::start();
    let mut alice = t.user("alice", "member");
    let (_, last) = alice.events_since(0, 0).unwrap();
    let url = t.url.clone();
    let owner = t.owner.clone();
    let poller = std::thread::spawn(move || {
        let mut s = RemoteSink::new(&url, &owner).unwrap();
        let t0 = Instant::now();
        let (evs, _) = s.events_since(last, 10).unwrap();
        (evs, t0.elapsed())
    });
    std::thread::sleep(Duration::from_millis(300));
    alice
        .call("deal_add", &json!({ "title": "Wake up" }))
        .unwrap();
    let (evs, took): (Vec<Value>, Duration) = poller.join().unwrap();
    assert!(evs.iter().any(|e| e["kind"] == "deal.added"), "{evs:?}");
    assert!(took < Duration::from_secs(2), "{took:?}");
}

#[test]
fn backup_via_host() {
    let t = Team::start();
    let mut owner = t.sink(&t.owner);
    owner
        .call("deal_add", &json!({ "title": "Keep me" }))
        .unwrap();
    let r = owner.call("host_backup", &json!({})).unwrap();
    let path = std::path::PathBuf::from(r["path"].as_str().unwrap());
    assert!(path.starts_with(t.dir.path()));
    let copy = Crm::open(&path).unwrap();
    assert_eq!(copy.deal_list(&Default::default()).unwrap().len(), 1);
}

#[test]
fn team_host_refuses_file_tools() {
    // A member must not make the host read or write its own disk.
    let t = Team::start();
    let mut alice = t.user("alice", "member");
    let d = alice
        .call("deal_add", &json!({ "title": "Mock deal" }))
        .unwrap();
    let q = alice
        .call("deal_quote_create", &json!({ "deal_id": d["id"] }))
        .unwrap();
    let out = t.dir.path().join("x").display().to_string();
    for (tool, args) in [
        (
            "deal_quote_render",
            json!({ "id": q["id"], "out_dir": out, "format": "typ" }),
        ),
        (
            "deal_quote_mail_draft",
            json!({ "id": q["id"], "out_dir": out }),
        ),
        (
            "deal_mail_draft",
            json!({ "contact_id": 1, "subject": "x", "body": "y", "out_dir": out }),
        ),
        ("deal_mail_ingest", json!({ "path": out })),
    ] {
        match alice.call(tool, &args) {
            Err(SinkError::Tool(e)) => assert!(e.contains("host machine"), "{tool}: {e}"),
            other => panic!("{tool}: {other:?}"),
        }
    }
    assert!(!t.dir.path().join("x").exists());
}
