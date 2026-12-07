#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use chrono::NaiveDate;
use craft_biz::bus::{Bus, EventState};
use dealcraft_core::{call_tool, Ctx};
use dealcraft_store::Crm;
use serde_json::{json, Value};
use tempfile::TempDir;

fn ctx_with_bus() -> (Ctx, TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let c = Ctx {
        crm: Crm::open_memory().unwrap(),
        actor: "user:joe.mocky".into(),
        today: NaiveDate::from_ymd_opt(2026, 12, 4),
        bus: Some(Bus::new(dir.path())),
    };
    (c, dir)
}

fn ok(c: &mut Ctx, name: &str, args: Value) -> Value {
    call_tool(c, name, &args).unwrap_or_else(|e| panic!("{name} {args}: {e}"))
}

fn bus(dir: &TempDir) -> Bus {
    Bus::new(dir.path())
}

/// Org + contact with e-mail + open deal; returns the deal JSON.
fn deal(c: &mut Ctx) -> Value {
    let org = ok(
        c,
        "deal_org_add",
        json!({ "name": "Mock Software GmbH", "domain": "mock-software.example" }),
    )["id"]
        .clone();
    let p = ok(
        c,
        "deal_contact_add",
        json!({ "first_name": "Hannes", "last_name": "Mockinger", "email": "hannes@mock-software.example", "org_id": org }),
    )["id"]
        .clone();
    ok(
        c,
        "deal_add",
        json!({ "title": "Wartung 2027", "org_id": org, "contact_id": p, "value": "3.000,00", "recurring_months": 12 }),
    )
}

#[test]
fn win_emits_deal_won_to_gaincraft() {
    let (mut c, dir) = ctx_with_bus();
    let d = deal(&mut c);
    let won = ok(
        &mut c,
        "deal_win",
        json!({ "id": d["id"], "version": d["version"] }),
    );
    assert_eq!(won["status"], "won");
    let id = won["bus"]["gaincraft"].as_str().unwrap().to_string();
    let evs = bus(&dir).pending("gaincraft").unwrap();
    assert_eq!(evs.len(), 1);
    let e = &evs[0];
    assert_eq!(
        (e.id.as_str(), e.kind.as_str(), e.source.as_str()),
        (id.as_str(), "deal.won", "dealcraft")
    );
    assert_eq!(e.payload["org"], "Mock Software GmbH");
    assert_eq!(e.payload["org_domain"], "mock-software.example");
    assert_eq!(e.payload["contact_email"], "hannes@mock-software.example");
    assert_eq!(e.payload["value_cents"], 300_000);
    assert_eq!(e.payload["recurring_months"], 12);
    assert_eq!(e.payload["closed_on"], "2026-12-04");
}

#[test]
fn accept_emits_quote_accepted_to_billcraft() {
    let (mut c, dir) = ctx_with_bus();
    let d = deal(&mut c);
    let q = ok(&mut c, "deal_quote_create", json!({ "deal_id": d["id"] }));
    let id = q["id"].clone();
    let q = ok(
        &mut c,
        "deal_quote_line_add",
        json!({ "id": id, "version": q["version"], "description": "Wartung", "qty": "2", "unit_price": "1.500,00" }),
    );
    let q = ok(
        &mut c,
        "deal_quote_send",
        json!({ "id": id, "version": q["version"] }),
    );
    let q = ok(
        &mut c,
        "deal_quote_accept",
        json!({ "id": id, "version": q["version"] }),
    );
    assert!(q["bus"]["billcraft"].is_string(), "{q}");
    let e = &bus(&dir).pending("billcraft").unwrap()[0];
    assert_eq!(e.kind, "quote.accepted");
    let p = &e.payload;
    assert_eq!(p["quote_number"], "Q-2026-001");
    assert_eq!(p["revision"], 1);
    assert_eq!(p["customer"], "Mock Software GmbH");
    assert_eq!(p["customer_email"], "hannes@mock-software.example");
    assert_eq!(p["lines"][0]["qty_milli"], 2000);
    assert_eq!(p["lines"][0]["unit_cents"], 150_000);
    assert_eq!(p["lines"][0]["vat_pct"], 20);
    assert_eq!(
        (
            p["net_cents"].clone(),
            p["vat_cents"].clone(),
            p["gross_cents"].clone()
        ),
        (json!(300_000), json!(60_000), json!(360_000))
    );
}

#[test]
fn contract_request_emits() {
    let (mut c, dir) = ctx_with_bus();
    let d = deal(&mut c);
    let r = ok(
        &mut c,
        "deal_contract_request",
        json!({ "id": d["id"], "term_months": 24 }),
    );
    assert!(r["bus"]["contractcraft"].is_string(), "{r}");
    let e = &bus(&dir).pending("contractcraft").unwrap()[0];
    assert_eq!(e.kind, "contract.requested");
    assert_eq!(e.payload["counterparty"], "Mock Software GmbH");
    assert_eq!(e.payload["term_months"], 24);
    assert_eq!(e.payload["value_cents"], 300_000);
    assert_eq!(
        e.payload["annual_value_cents"], 300_000,
        "3.000,00 every 12 months"
    );
    // a note on the deal records the request
    let acts = ok(
        &mut c,
        "deal_activity_list",
        json!({ "deal_id": d["id"], "include_done": true }),
    );
    assert!(acts.as_array().unwrap().iter().any(|a| a["kind"] == "note"));
    // lost deals get no contract
    let lost = ok(&mut c, "deal_add", json!({ "title": "Nope" }));
    ok(
        &mut c,
        "deal_lose",
        json!({ "id": lost["id"], "version": lost["version"], "reason": "too expensive" }),
    );
    assert!(call_tool(
        &mut c,
        "deal_contract_request",
        &json!({ "id": lost["id"] })
    )
    .is_err());
}

#[test]
fn task_requested_only_when_pipeline_opted_in() {
    let (mut c, dir) = ctx_with_bus();
    let d = deal(&mut c);
    let task = json!({ "kind": "task", "subject": "Wartungsvertrag vorbereiten", "deal_id": d["id"], "due": "10.12.2026" });
    let a = ok(&mut c, "deal_activity_add", task.clone());
    assert!(a.get("bus").is_none(), "{a}");
    assert!(bus(&dir).pending("taskcraft").unwrap().is_empty());
    let pid = d["pipeline_id"].clone();
    ok(
        &mut c,
        "deal_pipeline_send_tasks",
        json!({ "id": pid, "on": true }),
    );
    let a = ok(&mut c, "deal_activity_add", task);
    assert!(a["bus"]["taskcraft"].is_string(), "{a}");
    // calls are not tasks
    ok(
        &mut c,
        "deal_activity_add",
        json!({ "kind": "call", "subject": "Anrufen", "deal_id": d["id"] }),
    );
    let evs = bus(&dir).pending("taskcraft").unwrap();
    assert_eq!(evs.len(), 1);
    assert_eq!(evs[0].kind, "task.requested");
    assert_eq!(evs[0].payload["title"], "Wartungsvertrag vorbereiten");
    assert_eq!(evs[0].payload["due_date"], "2026-12-10");
    assert_eq!(
        evs[0].payload["labels"],
        json!(["dealcraft", format!("deal-{}", d["id"])])
    );
}

#[test]
fn bus_off_is_not_an_error() {
    let mut c = Ctx {
        crm: Crm::open_memory().unwrap(),
        actor: "user:joe".into(),
        today: NaiveDate::from_ymd_opt(2026, 12, 4),
        bus: None,
    };
    let d = deal(&mut c);
    let won = ok(
        &mut c,
        "deal_win",
        json!({ "id": d["id"], "version": d["version"] }),
    );
    assert_eq!(won["bus"], "off");
    assert_eq!(
        ok(&mut c, "deal_inbox_drain", json!({}))["applied"],
        json!([])
    );
    assert_eq!(ok(&mut c, "deal_outbox_list", json!({})), json!([]));
    let e = call_tool(&mut c, "deal_contract_request", &json!({ "id": d["id"] })).unwrap_err();
    assert!(e.contains("bus"), "{e}");
}

#[test]
fn outbox_lists_state_at_target() {
    let (mut c, dir) = ctx_with_bus();
    let d = deal(&mut c);
    ok(
        &mut c,
        "deal_win",
        json!({ "id": d["id"], "version": d["version"] }),
    );
    let b = bus(&dir);
    let ev = &b.pending("gaincraft").unwrap()[0];
    b.reject("gaincraft", &ev.id, "no such account type")
        .unwrap();
    let out = ok(&mut c, "deal_outbox_list", json!({}));
    assert_eq!(out[0]["target"], "gaincraft");
    assert_eq!(out[0]["state"], "failed");
    assert_eq!(out[0]["error"], "no such account type");
}

#[test]
fn drain_form_submitted_makes_lead() {
    let (mut c, dir) = ctx_with_bus();
    let b = bus(&dir);
    b.emit("formcraft", "dealcraft", "form.submitted", json!({ "form": "kontakt", "name": "Joe Mocky", "email": "joe@mocky.example", "company": "Mocky Consulting OG", "message": "Bitte um Rückruf", "consent": true })).unwrap();
    b.emit("formcraft", "dealcraft", "form.submitted", json!({ "form": "newsletter", "fields": { "name": "Hannes Mockinger", "email": "hannes@mock-software.example" } })).unwrap();
    let r = ok(&mut c, "deal_inbox_drain", json!({}));
    assert_eq!(r["applied"].as_array().unwrap().len(), 2, "{r}");
    let leads = ok(&mut c, "deal_lead_list", json!({}));
    let first = leads
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["email"] == "joe@mocky.example")
        .unwrap()
        .clone();
    assert_eq!(first["source"], "web form kontakt");
    assert_eq!(first["lawful_basis"], "consent");
    assert_eq!(first["org_name"], "Mocky Consulting OG");
    assert!(first["notes"].as_str().unwrap().contains("Rückruf"));
    let second = leads
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["email"] == "hannes@mock-software.example")
        .unwrap()
        .clone();
    assert_eq!(second["lawful_basis"], "legitimate_interest");
    assert_eq!(
        b.history("dealcraft", EventState::Done, 10).unwrap().len(),
        2
    );
}

#[test]
fn drain_renewal_makes_deal_and_org() {
    let (mut c, dir) = ctx_with_bus();
    ok(
        &mut c,
        "deal_org_add",
        json!({ "name": "Mockingbird Inc." }),
    );
    let b = bus(&dir);
    b.emit(
        "gaincraft",
        "dealcraft",
        "renewal.due",
        json!({ "account": "mockingbird inc.", "value_cents": 1_200_000, "due": "2027-03-31" }),
    )
    .unwrap();
    b.emit(
        "gaincraft",
        "dealcraft",
        "expansion.requested",
        json!({ "account": "Neue Kunde GmbH", "note": "mehr Lizenzen" }),
    )
    .unwrap();
    let r = ok(&mut c, "deal_inbox_drain", json!({}));
    assert_eq!(r["applied"].as_array().unwrap().len(), 2, "{r}");
    let orgs = ok(&mut c, "deal_org_list", json!({}));
    assert_eq!(
        orgs.as_array().unwrap().len(),
        2,
        "existing org reused, one created: {orgs}"
    );
    let deals = ok(&mut c, "deal_list", json!({}));
    let renewal = deals
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["title"] == "Renewal: Mockingbird Inc.")
        .unwrap();
    assert_eq!(renewal["value_cents"], 1_200_000);
    assert_eq!(renewal["expected_close"], "2027-03-31");
    assert!(deals
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["title"] == "Expansion: Neue Kunde GmbH"));
}

#[test]
fn drain_redelivery_is_deduped() {
    let (mut c, dir) = ctx_with_bus();
    let b = bus(&dir);
    let ev = b
        .emit(
            "formcraft",
            "dealcraft",
            "form.submitted",
            json!({ "name": "Joe Mocky", "email": "joe@mocky.example" }),
        )
        .unwrap();
    ok(&mut c, "deal_inbox_drain", json!({}));
    // simulate a crash after the write but before the ack: same event again
    let done = dir
        .path()
        .join("dealcraft")
        .join("done")
        .join(format!("{}.json", ev.id));
    let inbox = dir
        .path()
        .join("dealcraft")
        .join("inbox")
        .join(format!("{}.json", ev.id));
    std::fs::copy(&done, &inbox).unwrap();
    std::fs::remove_file(&done).unwrap();
    let r = ok(&mut c, "deal_inbox_drain", json!({}));
    assert_eq!(r["applied"][0]["result"], "already applied", "{r}");
    assert_eq!(
        ok(&mut c, "deal_lead_list", json!({}))
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn drain_unknown_kind_rejected() {
    let (mut c, dir) = ctx_with_bus();
    let b = bus(&dir);
    b.emit("shopcraft", "dealcraft", "order.paid", json!({}))
        .unwrap();
    b.emit(
        "formcraft",
        "dealcraft",
        "form.submitted",
        json!({ "email": "not-an-address" }),
    )
    .unwrap();
    let r = ok(&mut c, "deal_inbox_drain", json!({}));
    assert_eq!(r["rejected"].as_array().unwrap().len(), 2, "{r}");
    assert_eq!(
        b.history("dealcraft", EventState::Failed, 10)
            .unwrap()
            .len(),
        2
    );
}
