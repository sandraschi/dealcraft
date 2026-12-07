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

// ---------- Task 2: pipeline board ----------

use craft_biz_ui::kanban::Event as KEvent;

fn moved(card: &str, to: &str) -> KEvent {
    KEvent::Moved {
        card: card.into(),
        from: String::new(),
        to: to.into(),
        from_lane: String::new(),
        to_lane: String::new(),
        index: 0,
    }
}

#[test]
fn board_model_from_demo() {
    let a = app(true);
    let (cols, cards) = a.board_cards();
    assert_eq!(cols.len(), 5);
    let open = a.board["columns"].as_array().unwrap();
    let n: usize = open
        .iter()
        .map(|c| c["deals"].as_array().unwrap().len())
        .sum();
    assert_eq!(cards.len(), n);
    let sums = a.column_sums();
    for (c, s) in open.iter().zip(&sums) {
        assert_eq!(c["total_cents"].as_i64().unwrap(), s.0);
        assert_eq!(c["weighted_cents"].as_i64().unwrap(), s.1);
        assert_eq!(c["other_currency_count"].as_u64().unwrap() as usize, s.2);
    }
    assert!(
        sums.iter().any(|s| s.2 == 1),
        "the USD demo deal is counted apart"
    );
}

#[test]
fn usd_card_shows_usd() {
    let a = app(true);
    let (_, cards) = a.board_cards();
    let us = cards
        .iter()
        .find(|c| c.title.starts_with("US pilot"))
        .unwrap();
    assert!(us.meta.iter().any(|m| m.contains("USD")), "{:?}", us.meta);
}

#[test]
fn move_event_moves_deal() {
    let mut a = app(true);
    let (cols, cards) = a.board_cards();
    let card = &cards[0];
    let target = cols
        .iter()
        .find(|c| c.id != card.column)
        .unwrap()
        .id
        .clone();
    let act = a.board_action(&moved(&card.id, &target)).unwrap();
    let Action::Run { tool, args, .. } = act else {
        panic!("{act:?}")
    };
    assert_eq!(tool, "deal_move");
    let before = args["version"].as_i64().unwrap();
    a.call(&tool, &args).unwrap();
    a.reload().unwrap();
    let d = a
        .read(
            "deal_show",
            json!({ "id": card.id.parse::<i64>().unwrap() }),
        )
        .unwrap();
    assert_eq!(d["deal"]["stage_id"].as_i64().unwrap().to_string(), target);
    assert_eq!(d["deal"]["version"].as_i64().unwrap(), before + 1);
}

#[test]
fn add_and_select_events() {
    let a = app(true);
    let (cols, cards) = a.board_cards();
    match a.board_action(&KEvent::Add {
        column: cols[1].id.clone(),
        lane: String::new(),
    }) {
        Some(Action::Form { tool, prefill }) => {
            assert_eq!(tool, "deal_add");
            assert!(prefill.contains(&("stage_id".to_string(), cols[1].id.clone())));
        }
        other => panic!("{other:?}"),
    }
    let id: i64 = cards[0].id.parse().unwrap();
    assert_eq!(
        a.board_action(&KEvent::Select(cards[0].id.clone())),
        Some(Action::Select(Sel::Deal(id)))
    );
}

#[test]
fn stale_move_names_other_person() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("deal.db");
    let crm = dealcraft_store::Crm::open(&db).unwrap();
    let mut a = DealApp::local(
        Ctx {
            crm,
            actor: "user:joe.mocky".into(),
            today: None,
        },
        "t".into(),
    );
    a.call("deal_add", &json!({ "title": "Shared deal" }))
        .unwrap();
    a.reload().unwrap();
    let (cols, cards) = a.board_cards();
    // Alice moves it from another process first.
    let mut other = Ctx {
        crm: dealcraft_store::Crm::open(&db).unwrap(),
        actor: "user:alice".into(),
        today: None,
    };
    dealcraft_core::call_tool(&mut other, "deal_move", &json!({ "id": cards[0].id.parse::<i64>().unwrap(), "version": 1, "stage_id": cols[2].id.parse::<i64>().unwrap() })).unwrap();
    let Action::Run { tool, args, .. } = a.board_action(&moved(&cards[0].id, &cols[3].id)).unwrap()
    else {
        panic!()
    };
    let err = a.call(&tool, &args).unwrap_err();
    assert!(err.contains("Changed by user:alice"), "{err}");
}
