#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use chrono::NaiveDate;
use dealcraft_core::{call_tool, parse_qty, quote_doc, Ctx};
use dealcraft_store::Crm;
use serde_json::{json, Value};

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

fn deal(c: &mut Ctx) -> i64 {
    let org = ok(c, "deal_org_add", json!({ "name": "Mock Software GmbH" }))["id"]
        .as_i64()
        .unwrap();
    ok(
        c,
        "deal_add",
        json!({ "title": "Wartung 2027", "org_id": org, "value": "3.000,00" }),
    )["id"]
        .as_i64()
        .unwrap()
}

fn v(x: &Value) -> i64 {
    x["version"].as_i64().unwrap()
}

#[test]
fn qty_parse() {
    assert_eq!(parse_qty("2").unwrap(), 2000);
    assert_eq!(parse_qty("1,5").unwrap(), 1500);
    assert_eq!(parse_qty("0,125").unwrap(), 125);
    assert_eq!(parse_qty("1.000").unwrap(), 1_000_000);
    assert!(parse_qty("1,2345").is_err());
    assert!(parse_qty("-1").is_err());
    assert!(parse_qty("abc").is_err());
}

#[test]
fn quote_flow_through_tools() {
    let mut c = ctx();
    let d = deal(&mut c);
    let q = ok(&mut c, "deal_quote_create", json!({ "deal_id": d }));
    assert_eq!(q["number"], "Q-2026-001");
    assert_eq!(
        q["valid_until"], "2027-01-03",
        "default validity is 30 days"
    );
    let id = q["id"].as_i64().unwrap();
    let q = ok(
        &mut c,
        "deal_quote_line_add",
        json!({ "id": id, "version": v(&q), "description": "Wartung", "qty": "2", "unit_price": "1.500,00" }),
    );
    let q = ok(
        &mut c,
        "deal_quote_line_add",
        json!({ "id": id, "version": v(&q), "description": "Fachbuch", "unit_price": "99,90", "vat": 10 }),
    );
    let q = ok(
        &mut c,
        "deal_quote_update",
        json!({ "id": id, "version": v(&q), "discount_pct": "5" }),
    );
    assert_eq!(q["discount_bp"], 500);
    assert_eq!(q["totals"]["gross_cents"], 352_439);
    let q = ok(
        &mut c,
        "deal_quote_send",
        json!({ "id": id, "version": v(&q) }),
    );
    assert_eq!(q["status"], "sent");
    let q = ok(
        &mut c,
        "deal_quote_accept",
        json!({ "id": id, "version": v(&q) }),
    );
    assert_eq!(q["status"], "accepted");
    let list = ok(&mut c, "deal_quote_list", json!({ "deal_id": d }));
    assert_eq!(list.as_array().unwrap().len(), 1);
    let shown = ok(&mut c, "deal_quote_show", json!({ "id": id }));
    assert_eq!(shown["customer"], "Mock Software GmbH");
    assert_eq!(shown["deal_title"], "Wartung 2027");
}

#[test]
fn revise_and_reject_through_tools() {
    let mut c = ctx();
    let d = deal(&mut c);
    let q = ok(
        &mut c,
        "deal_quote_create",
        json!({ "deal_id": d, "valid_until": "31.12.2026" }),
    );
    let id = q["id"].as_i64().unwrap();
    let q = ok(
        &mut c,
        "deal_quote_line_add",
        json!({ "id": id, "version": v(&q), "description": "X", "unit_price": "10" }),
    );
    let line = q["lines"][0]["id"].as_i64().unwrap();
    let q = ok(
        &mut c,
        "deal_quote_line_remove",
        json!({ "id": id, "version": v(&q), "line_id": line }),
    );
    let q = ok(
        &mut c,
        "deal_quote_line_add",
        json!({ "id": id, "version": v(&q), "description": "Y", "unit_price": "20" }),
    );
    let q = ok(
        &mut c,
        "deal_quote_send",
        json!({ "id": id, "version": v(&q) }),
    );
    let q = ok(
        &mut c,
        "deal_quote_reject",
        json!({ "id": id, "version": v(&q) }),
    );
    assert_eq!(q["status"], "rejected");
    let r = ok(&mut c, "deal_quote_revise", json!({ "id": id }));
    assert_eq!(r["revision"], 2);
    assert_eq!(r["status"], "draft");
}

#[test]
fn company_settings_roundtrip() {
    let mut c = ctx();
    assert_eq!(
        ok(&mut c, "deal_company_show", json!({}))["name"],
        Value::Null
    );
    ok(
        &mut c,
        "deal_company_set",
        json!({ "name": "Mocky Consulting OG", "address": "Alser Str. 1\n1090 Wien", "vat_id": "ATU12345678" }),
    );
    let s = ok(&mut c, "deal_company_show", json!({}));
    assert_eq!(s["name"], "Mocky Consulting OG");
    assert_eq!(s["vat_id"], "ATU12345678");
}

#[test]
fn render_typ_escapes_and_lists_lines() {
    let mut c = ctx();
    let d = deal(&mut c);
    ok(
        &mut c,
        "deal_company_set",
        json!({ "name": "Mocky \"Consulting\" OG" }),
    );
    let q = ok(&mut c, "deal_quote_create", json!({ "deal_id": d }));
    let id = q["id"].as_i64().unwrap();
    ok(
        &mut c,
        "deal_quote_line_add",
        json!({ "id": id, "version": v(&q), "description": "Support #1 *24/7* $5 \\ [x]", "qty": "1,5", "unit_price": "1.200,00" }),
    );
    let dir = tempfile::tempdir().unwrap();
    let r = ok(
        &mut c,
        "deal_quote_render",
        json!({ "id": id, "out_dir": dir.path().to_str().unwrap(), "format": "typ" }),
    );
    let path = r["typ"].as_str().unwrap();
    assert!(path.ends_with("Q-2026-001-r1.typ"), "{path}");
    let src = std::fs::read_to_string(path).unwrap();
    assert!(src.contains(r#""Support #1 *24/7* $5 \\ [x]""#), "{src}");
    assert!(src.contains(r#""Mocky \"Consulting\" OG""#), "{src}");
    assert!(src.contains("1.800,00"), "line net in DE format: {src}");
    assert!(src.contains("Q-2026-001"));
    assert!(r["pdf"].is_null());
}

#[test]
fn render_pdf_missing_typst_is_clear() {
    let mut c = ctx();
    let d = deal(&mut c);
    let q = ok(&mut c, "deal_quote_create", json!({ "deal_id": d }));
    let id = q["id"].as_i64().unwrap();
    let dir = tempfile::tempdir().unwrap();
    std::env::set_var("DEALCRAFT_TYPST", "Z:/definitely/not/typst-xyz.exe");
    let e = call_tool(
        &mut c,
        "deal_quote_render",
        &json!({ "id": id, "out_dir": dir.path().to_str().unwrap() }),
    )
    .unwrap_err();
    std::env::remove_var("DEALCRAFT_TYPST");
    assert!(e.contains("Typst CLI"), "{e}");
    assert!(
        !dir.path().join("Q-2026-001-r1.pdf").exists(),
        "no fake PDF"
    );
}

#[test]
fn typst_source_is_self_contained() {
    // The template must not depend on fonts or packages that need a network.
    let src = quote_doc::TEMPLATE_HEAD;
    assert!(!src.contains("@preview"));
}
