#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use super::*;
use craft_biz_ui::app::{Args, Shell};
use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use serde_json::json;

pub(crate) fn app(demo: bool) -> DealApp {
    let ctx = Ctx {
        crm: dealcraft_store::Crm::open_memory().unwrap(),
        actor: "user:joe.mocky".into(),
        today: chrono::NaiveDate::from_ymd_opt(2026, 12, 4),
    };
    let mut a = DealApp::local(ctx, ":memory:".into());
    if demo {
        a.call("deal_demo_seed", &json!({})).unwrap();
    }
    a.reload().unwrap();
    a
}

pub(crate) fn english(sh: Shell<DealApp>) -> Shell<DealApp> {
    sh.with_args(&Args {
        lang: Some("en".into()),
        ..Args::default()
    })
}

pub(crate) fn harness(sh: Shell<DealApp>) -> Harness<'static, Shell<DealApp>> {
    let mut h = Harness::builder()
        .with_size([1440.0, 900.0])
        .build_ui_state(|ui, sh: &mut Shell<DealApp>| sh.show(ui), sh);
    h.run_steps(3);
    h
}

#[test]
fn default_db_has_no_machine_paths() {
    let p = dealcraft_core::default_db().display().to_string();
    assert!(!p.contains("Dev\\repos") && !p.contains("Dev/repos"), "{p}");
    assert!(p.ends_with("dealcraft.db"), "{p}");
}

#[test]
fn empty_database_renders_every_view() {
    for dark in [false, true] {
        let mut h = harness(english(Shell::new(app(false), None)));
        if dark {
            craft_biz_ui::theme::apply(&h.ctx, true);
        }
        for v in 0..VIEWS {
            h.state_mut().view = v;
            h.run_steps(3);
        }
        h.state_mut().view = V_PIPELINE;
        h.run_steps(3);
        assert!(h.query_by_label_contains("Load demo data").is_some());
    }
}

#[test]
fn demo_database_renders_every_view() {
    let mut h = harness(english(Shell::new(app(true), None)));
    for v in 0..VIEWS {
        h.state_mut().view = v;
        h.run_steps(3);
    }
}

#[test]
fn smoke_tool_runs() {
    let mut a = app(false);
    let tool = a.smoke_tool();
    assert!(a.call(tool, &json!({})).is_ok());
}

#[test]
fn call_routes_through_sink() {
    let mut a = app(false);
    a.call("deal_add", &json!({ "title": "Window deal" }))
        .unwrap();
    let list = a.read("deal_list", json!({})).unwrap();
    assert_eq!(list[0]["title"], "Window deal");
    assert_eq!(list[0]["owner"], "joe.mocky");
}
