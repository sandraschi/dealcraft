#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use chrono::NaiveDate;
use dealcraft_core::{call_tool, demo_seed, handle, is_read_only, tools, Ctx};
use dealcraft_store::Crm;
use serde_json::{json, Value};

fn ctx(actor: &str) -> Ctx {
    Ctx {
        crm: Crm::open_memory().unwrap(),
        actor: actor.into(),
        today: NaiveDate::from_ymd_opt(2026, 12, 4),
        bus: None,
    }
}

fn ok(c: &mut Ctx, name: &str, args: Value) -> Value {
    call_tool(c, name, &args).unwrap_or_else(|e| panic!("{name} {args}: {e}"))
}

const RO_SUFFIXES: &[&str] = &[
    "_list", "_show", "_status", "_board", "_history", "_export", "_my_work",
];

#[test]
fn every_tool_is_listed_and_flagged() {
    let ts = tools();
    assert!(ts.len() >= 40, "{}", ts.len());
    let mut names: Vec<&str> = ts.iter().map(|t| t["name"].as_str().unwrap()).collect();
    for n in &names {
        assert!(n.starts_with("deal_"), "{n}");
        let looks_ro = RO_SUFFIXES.iter().any(|s| n.ends_with(s));
        assert_eq!(is_read_only(n), looks_ro, "{n}");
    }
    names.sort();
    names.dedup();
    assert_eq!(names.len(), ts.len(), "duplicate tool names");
    assert!(!is_read_only("nope"));
}

#[test]
fn handle_strips_prefix() {
    assert_eq!(handle("user:alice"), "alice");
    assert_eq!(handle("agent:mcp"), "mcp");
    assert_eq!(handle("user:Sandra S"), "sandra-s");
    assert_eq!(handle("bob"), "bob");
}

#[test]
fn read_only_tools_do_not_write() {
    let mut c = ctx("user:joe.mocky");
    ok(&mut c, "deal_demo_seed", json!({}));
    let deal = ok(&mut c, "deal_list", json!({}))[0]["id"]
        .as_i64()
        .unwrap();
    let org = ok(&mut c, "deal_org_list", json!({}))[0]["id"]
        .as_i64()
        .unwrap();
    let contact = ok(&mut c, "deal_contact_list", json!({}))[0]["id"]
        .as_i64()
        .unwrap();
    let lead = ok(&mut c, "deal_lead_list", json!({}))[0]["id"]
        .as_i64()
        .unwrap();
    let quote = ok(&mut c, "deal_quote_create", json!({"deal_id": deal}))["id"]
        .as_i64()
        .unwrap();
    let before = c.crm.last_event_id().unwrap();
    let calls: Vec<(&str, Value)> = vec![
        ("deal_quote_list", json!({"deal_id": deal})),
        ("deal_quote_show", json!({"id": quote})),
        ("deal_company_show", json!({})),
        ("deal_mail_list", json!({"contact_id": contact})),
        ("deal_outbox_list", json!({"limit": 5})),
        ("deal_status", json!({})),
        ("deal_my_work", json!({})),
        ("deal_owner_list", json!({})),
        ("deal_org_list", json!({"query": "mock"})),
        ("deal_org_show", json!({"id": org})),
        ("deal_contact_list", json!({})),
        ("deal_contact_show", json!({"id": contact})),
        ("deal_lead_list", json!({"status": "new"})),
        ("deal_lead_show", json!({"id": lead})),
        ("deal_pipeline_list", json!({})),
        ("deal_list", json!({"status": "open"})),
        ("deal_show", json!({"id": deal})),
        ("deal_board", json!({})),
        ("deal_activity_list", json!({"due": "week"})),
        ("deal_gdpr_export", json!({"contact": contact})),
        ("deal_history", json!({"since": 0, "limit": 5})),
    ];
    let ro: Vec<String> = tools()
        .iter()
        .filter_map(|t| t["name"].as_str())
        .filter(|n| is_read_only(n))
        .map(String::from)
        .collect();
    assert_eq!(
        ro.len(),
        calls.len(),
        "every read-only tool is exercised here"
    );
    for (n, a) in calls {
        assert!(is_read_only(n), "{n}");
        ok(&mut c, n, a);
    }
    assert_eq!(c.crm.last_event_id().unwrap(), before);
}

#[test]
fn money_and_dates_parse_de() {
    let mut c = ctx("user:alice");
    let d = ok(
        &mut c,
        "deal_add",
        json!({"title": "Mock", "value": "12.500,00", "expected_close": "31.12.2026"}),
    );
    assert_eq!(d["value_cents"], 1_250_000);
    assert_eq!(d["expected_close"], "2026-12-31");
    let d2 = ok(
        &mut c,
        "deal_add",
        json!({"title": "Iso", "value": "99", "expected_close": "2027-01-15"}),
    );
    assert_eq!(d2["value_cents"], 9_900);
    assert!(call_tool(
        &mut c,
        "deal_add",
        &json!({"title": "Bad", "value": "-5,00"})
    )
    .is_err());
    assert!(call_tool(
        &mut c,
        "deal_add",
        &json!({"title": "Bad", "expected_close": "31.13.2026"})
    )
    .is_err());
}

#[test]
fn conflict_is_host_conflict() {
    let mut a = ctx("user:alice");
    let d = ok(&mut a, "deal_add", json!({"title": "Mock"}));
    let stages = ok(&mut a, "deal_pipeline_list", json!({}))[0]["stages"].clone();
    let id = d["id"].as_i64().unwrap();
    ok(
        &mut a,
        "deal_move",
        json!({"id": id, "version": 1, "stage_id": stages[1]["id"]}),
    );
    a.actor = "user:bob".into();
    let err = call_tool(
        &mut a,
        "deal_move",
        &json!({"id": id, "version": 1, "stage_id": stages[2]["id"]}),
    )
    .unwrap_err();
    let c = craft_host::parse_conflict(&err).expect("conflict");
    assert_eq!(c.changed_by, "user:alice");
    assert_eq!(c.current["version"], 2);
}

#[test]
fn actor_becomes_owner() {
    let mut c = ctx("user:alice");
    let d = ok(&mut c, "deal_add", json!({"title": "Mine"}));
    assert_eq!(d["owner"], "alice");
    let owners = ok(&mut c, "deal_owner_list", json!({}));
    assert!(owners
        .as_array()
        .unwrap()
        .iter()
        .any(|o| o["handle"] == "alice"));
    let mut agent = ctx("agent:mcp");
    let d = ok(&mut agent, "deal_add", json!({"title": "By agent"}));
    assert_eq!(d["owner"], Value::Null, "agents do not become owners");
}

#[test]
fn my_work_for_caller() {
    let mut c = ctx("user:alice");
    let d = ok(&mut c, "deal_add", json!({"title": "Mine"}));
    ok(
        &mut c,
        "deal_activity_add",
        json!({"kind": "call", "subject": "late", "deal_id": d["id"], "due": "01.12.2026"}),
    );
    ok(
        &mut c,
        "deal_activity_add",
        json!({"kind": "call", "subject": "now", "deal_id": d["id"], "due": "04.12.2026"}),
    );
    ok(
        &mut c,
        "deal_activity_add",
        json!({"kind": "task", "subject": "soon", "deal_id": d["id"], "due": "08.12.2026"}),
    );
    let w = ok(&mut c, "deal_my_work", json!({}));
    assert_eq!(w["owner"], "alice");
    assert_eq!(w["overdue"][0]["subject"], "late");
    assert_eq!(w["today"][0]["subject"], "now");
    assert_eq!(w["next_7_days"][0]["subject"], "soon");
    assert_eq!(w["open_deals"].as_array().unwrap().len(), 1);
}

#[test]
fn gdpr_erase_needs_confirm() {
    let mut c = ctx("user:alice");
    let p = ok(
        &mut c,
        "deal_contact_add",
        json!({"first_name": "Joe", "last_name": "Mocky", "email": "joe@mocky.example"}),
    );
    let err = call_tool(&mut c, "deal_gdpr_erase", &json!({"contact": p["id"]})).unwrap_err();
    assert!(err.contains("confirm"), "{err}");
    ok(
        &mut c,
        "deal_gdpr_erase",
        json!({"contact": p["id"], "confirm": true}),
    );
    assert!(call_tool(&mut c, "deal_contact_show", &json!({"id": p["id"]})).is_err());
}

#[test]
fn demo_seed_only_on_empty() {
    let mut c = ctx("user:joe.mocky");
    let r = demo_seed(&mut c).unwrap();
    assert!(r["deals"].as_i64().unwrap() >= 5);
    let err = call_tool(&mut c, "deal_demo_seed", &json!({})).unwrap_err();
    assert!(err.contains("not empty"), "{err}");
    for o in ok(&mut c, "deal_org_list", json!({})).as_array().unwrap() {
        assert!(o["name"].as_str().unwrap().contains("DEMO"), "{o}");
        if let Some(d) = o["domain"].as_str() {
            assert!(d.ends_with(".example"), "{d}");
        }
    }
}

#[test]
fn full_sales_flow() {
    let mut c = ctx("user:joe.mocky");
    ok(
        &mut c,
        "deal_owner_upsert",
        json!({"handle": "hannes", "display": "Hannes Mockinger"}),
    );
    ok(
        &mut c,
        "deal_owner_active",
        json!({"handle": "hannes", "active": true}),
    );
    let org = ok(
        &mut c,
        "deal_org_add",
        json!({"name": "Mockingbird Inc.", "domain": "mockingbird.example"}),
    );
    let org = ok(
        &mut c,
        "deal_org_update",
        json!({"id": org["id"], "version": org["version"], "phone": "+43 1 234"}),
    );
    let p = ok(
        &mut c,
        "deal_contact_add",
        json!({"first_name": "Anna", "last_name": "Mockinger", "email": "anna@mockingbird.example", "lawful_basis": "consent", "source": "trade fair"}),
    );
    assert_eq!(p["org_id"], org["id"]);
    ok(
        &mut c,
        "deal_contact_update",
        json!({"id": p["id"], "version": p["version"], "role": "CTO"}),
    );

    let l = ok(
        &mut c,
        "deal_lead_add",
        json!({"title": "Inbound", "person_name": "Joe Mocky", "org_name": "Mocky AG", "email": "joe@mocky.example"}),
    );
    let l = ok(
        &mut c,
        "deal_lead_update",
        json!({"id": l["id"], "version": l["version"], "status": "qualified"}),
    );
    let conv = ok(
        &mut c,
        "deal_lead_convert",
        json!({"id": l["id"], "version": l["version"], "value": "8.000,00"}),
    );
    let deal = conv["deal"].clone();
    assert_eq!(deal["value_cents"], 800_000);

    let pl = ok(
        &mut c,
        "deal_pipeline_add",
        json!({"name": "Partners", "stages": [{"name": "Intro", "probability": 10}, {"name": "Signed", "probability": 90}]}),
    );
    let st = ok(
        &mut c,
        "deal_stage_add",
        json!({"pipeline_id": pl["id"], "name": "Pilot", "probability": 50, "position": 1}),
    );
    ok(
        &mut c,
        "deal_stage_update",
        json!({"id": st["id"], "name": "Pilot phase"}),
    );
    let spare = ok(
        &mut c,
        "deal_stage_add",
        json!({"pipeline_id": pl["id"], "name": "Spare", "probability": 5}),
    );
    ok(&mut c, "deal_stage_delete", json!({"id": spare["id"]}));

    let a = ok(
        &mut c,
        "deal_activity_add",
        json!({"kind": "meeting", "subject": "Demo", "deal_id": deal["id"], "due": "05.12.2026", "time": "10:30", "duration_min": 60}),
    );
    let a = ok(
        &mut c,
        "deal_activity_update",
        json!({"id": a["id"], "version": a["version"], "subject": "Product demo"}),
    );
    ok(
        &mut c,
        "deal_activity_done",
        json!({"id": a["id"], "version": a["version"]}),
    );

    let stages = ok(&mut c, "deal_pipeline_list", json!({}))[0]["stages"].clone();
    let d = ok(
        &mut c,
        "deal_move",
        json!({"id": deal["id"], "version": deal["version"], "stage_id": stages[3]["id"]}),
    );
    let d = ok(
        &mut c,
        "deal_update",
        json!({"id": d["id"], "version": d["version"], "commit": true}),
    );
    let d = ok(
        &mut c,
        "deal_win",
        json!({"id": d["id"], "version": d["version"]}),
    );
    assert_eq!(d["status"], "won");
    assert_eq!(d["closed_on"], "2026-12-04");

    let l2 = ok(&mut c, "deal_lead_add", json!({"title": "Spam-ish"}));
    ok(
        &mut c,
        "deal_lead_disqualify",
        json!({"id": l2["id"], "version": l2["version"], "reason": "not a fit"}),
    );

    let d2 = ok(
        &mut c,
        "deal_add",
        json!({"title": "Second", "owner": "hannes"}),
    );
    let d2 = ok(
        &mut c,
        "deal_lose",
        json!({"id": d2["id"], "version": d2["version"], "reason": "went with competitor"}),
    );
    let d2 = ok(
        &mut c,
        "deal_reopen",
        json!({"id": d2["id"], "version": d2["version"]}),
    );
    assert_eq!(d2["status"], "open");
    let r = ok(
        &mut c,
        "deal_reassign",
        json!({"from": "hannes", "to": "joe.mocky"}),
    );
    assert_eq!(r["deals"], 1);
    let x = ok(&mut c, "deal_gdpr_export", json!({"lead": l2["id"]}));
    assert_eq!(x["lead"]["title"], "Spam-ish");
    ok(
        &mut c,
        "deal_gdpr_erase",
        json!({"lead": l2["id"], "confirm": true}),
    );
}
