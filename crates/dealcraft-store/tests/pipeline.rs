#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use chrono::NaiveDate;
use dealcraft_store::{Crm, CrmError, DealFilter, DealPatch, DealStatus, NewDeal};

fn crm() -> Crm {
    Crm::open_memory().unwrap()
}

fn d(s: &str) -> NaiveDate {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
}

fn deal(title: &str, cents: i64, currency: Option<&str>) -> NewDeal {
    NewDeal {
        title: title.into(),
        value_cents: cents,
        currency: currency.map(Into::into),
        ..Default::default()
    }
}

#[test]
fn default_pipeline_exists() {
    let c = crm();
    let ps = c.pipeline_list().unwrap();
    assert_eq!(ps.len(), 1);
    assert_eq!(ps[0].name, "Sales");
    let names: Vec<(&str, u8)> = ps[0]
        .stages
        .iter()
        .map(|s| (s.name.as_str(), s.probability))
        .collect();
    assert_eq!(
        names,
        [
            ("Lead in", 10),
            ("Contact made", 20),
            ("Proposal", 50),
            ("Negotiation", 75),
            ("Commit", 90)
        ]
    );
}

#[test]
fn deal_defaults_to_first_stage_and_records_history() {
    let mut c = crm();
    let p = &c.pipeline_list().unwrap()[0];
    let first = p.stages[0].id;
    let dl = c
        .deal_add(&deal("Mock deal", 100_000, None), "user:alice")
        .unwrap();
    assert_eq!(dl.stage_id, first);
    assert_eq!(dl.currency, "EUR");
    assert_eq!(dl.status, DealStatus::Open);
    let h = c.deal_history(dl.id).unwrap();
    assert_eq!(h.len(), 1);
    assert_eq!(h[0].from_stage, None);
    assert_eq!(h[0].to_stage, first);
}

#[test]
fn move_records_history_and_refuses_other_pipeline() {
    let mut c = crm();
    let sales = c.pipeline_list().unwrap()[0].clone();
    let other = c
        .pipeline_add("Partners", &[("Intro", 10), ("Signed", 90)], "t")
        .unwrap();
    let dl = c.deal_add(&deal("Mock", 1, None), "t").unwrap();
    let moved = c
        .deal_move(dl.id, 1, sales.stages[2].id, "user:bob")
        .unwrap();
    assert_eq!(moved.stage_id, sales.stages[2].id);
    assert_eq!(moved.version, 2);
    assert_eq!(c.deal_history(dl.id).unwrap().len(), 2);
    assert!(matches!(
        c.deal_move(dl.id, 2, other.stages[0].id, "t"),
        Err(CrmError::Invalid(_))
    ));
}

#[test]
fn win_lose_reopen() {
    let mut c = crm();
    let stages = c.pipeline_list().unwrap()[0].stages.clone();
    let dl = c.deal_add(&deal("Mock", 1, None), "t").unwrap();
    assert!(matches!(
        c.deal_lose(dl.id, 1, "", d("2026-12-07"), "t"),
        Err(CrmError::Invalid(_))
    ));
    let lost = c
        .deal_lose(dl.id, 1, "price too high", d("2026-12-07"), "t")
        .unwrap();
    assert_eq!(lost.status, DealStatus::Lost);
    assert_eq!(lost.lost_reason.as_deref(), Some("price too high"));
    assert_eq!(lost.closed_on, Some(d("2026-12-07")));
    assert!(matches!(
        c.deal_move(dl.id, lost.version, stages[1].id, "t"),
        Err(CrmError::Invalid(_))
    ));
    let open = c.deal_reopen(dl.id, lost.version, "t").unwrap();
    assert_eq!(open.status, DealStatus::Open);
    assert_eq!(open.closed_on, None);
    assert_eq!(open.lost_reason, None);
    let won = c
        .deal_win(dl.id, open.version, d("2026-12-08"), "t")
        .unwrap();
    assert_eq!(won.status, DealStatus::Won);
    assert!(matches!(
        c.deal_win(dl.id, won.version, d("2026-12-08"), "t"),
        Err(CrmError::Invalid(_))
    ));
}

#[test]
fn stage_delete_rules() {
    let mut c = crm();
    let stages = c.pipeline_list().unwrap()[0].stages.clone();
    c.deal_add(&deal("Mock", 1, None), "t").unwrap();
    match c.stage_delete(stages[0].id, "t") {
        Err(CrmError::Invalid(m)) => assert!(m.contains("has deals"), "{m}"),
        other => panic!("{other:?}"),
    }
    c.stage_delete(stages[4].id, "t").unwrap();
    // A stage a deal has passed through keeps its history: refuse, do not delete history.
    let dl = c.deal_add(&deal("Passing", 1, None), "t").unwrap();
    let dl = c.deal_move(dl.id, 1, stages[3].id, "t").unwrap();
    c.deal_move(dl.id, dl.version, stages[1].id, "t").unwrap();
    match c.stage_delete(stages[3].id, "t") {
        Err(CrmError::Invalid(m)) => assert!(m.contains("history"), "{m}"),
        other => panic!("{other:?}"),
    }
    let p = c.pipeline_add("Tiny", &[("Only", 50)], "t").unwrap();
    match c.stage_delete(p.stages[0].id, "t") {
        Err(CrmError::Invalid(m)) => assert!(m.contains("last stage"), "{m}"),
        other => panic!("{other:?}"),
    }
    let s = c.stage_add(p.id, "Second", 70, Some(0), "t").unwrap();
    let p = c
        .pipeline_list()
        .unwrap()
        .into_iter()
        .find(|x| x.id == p.id)
        .unwrap();
    assert_eq!(p.stages[0].id, s.id, "position 0 puts it first");
    let s2 = c
        .stage_update(s.id, Some("Renamed"), Some(60), None, "t")
        .unwrap();
    assert_eq!((s2.name.as_str(), s2.probability), ("Renamed", 60));
    assert!(matches!(
        c.stage_add(p.id, "Bad", 101, None, "t"),
        Err(CrmError::Invalid(_))
    ));
}

#[test]
fn board_totals_eur_only() {
    let mut c = crm();
    let p = c.pipeline_list().unwrap()[0].clone();
    let proposal = p.stages[2].id; // 50 %
    for (cents, cur) in [(1_000_000, None), (250_000, None), (100_000, Some("USD"))] {
        let dl = c.deal_add(&deal("Mock", cents, cur), "t").unwrap();
        c.deal_move(dl.id, 1, proposal, "t").unwrap();
    }
    let lost = c.deal_add(&deal("Lost", 999, None), "t").unwrap();
    c.deal_move(lost.id, 1, proposal, "t").unwrap();
    c.deal_lose(lost.id, 2, "no budget", d("2026-12-07"), "t")
        .unwrap();
    let b = c.board(p.id).unwrap();
    let col = b.columns.iter().find(|x| x.stage.id == proposal).unwrap();
    assert_eq!(col.deals.len(), 3, "lost deals are not on the board");
    assert_eq!(col.total_cents, 1_250_000);
    assert_eq!(col.weighted_cents, 625_000);
    assert_eq!(col.other_currency_count, 1);
    assert_eq!(b.columns.len(), 5);
}

#[test]
fn negative_value_and_bad_currency_refused() {
    let mut c = crm();
    assert!(matches!(
        c.deal_add(&deal("x", -1, None), "t"),
        Err(CrmError::Invalid(_))
    ));
    for bad in ["eur", "EURO", "E1R"] {
        assert!(
            matches!(
                c.deal_add(&deal("x", 1, Some(bad)), "t"),
                Err(CrmError::Invalid(_))
            ),
            "{bad}"
        );
    }
    assert!(matches!(
        c.deal_add(&deal("", 1, None), "t"),
        Err(CrmError::Invalid(_))
    ));
}

#[test]
fn deal_conflict_names_winner() {
    let mut c = crm();
    let stages = c.pipeline_list().unwrap()[0].stages.clone();
    let dl = c.deal_add(&deal("Mock", 1, None), "user:joe").unwrap();
    c.deal_move(dl.id, 1, stages[1].id, "user:alice").unwrap();
    match c.deal_move(dl.id, 1, stages[2].id, "user:bob") {
        Err(CrmError::Conflict {
            current,
            changed_by,
        }) => {
            assert_eq!(changed_by, "user:alice");
            assert_eq!(current["stage_id"], stages[1].id);
        }
        other => panic!("{other:?}"),
    }
    let patched = c
        .deal_update(
            dl.id,
            2,
            &DealPatch {
                commit: Some(true),
                ..Default::default()
            },
            "user:bob",
        )
        .unwrap();
    assert!(patched.commit);
    let f = DealFilter {
        status: Some(DealStatus::Open),
        ..Default::default()
    };
    assert_eq!(c.deal_list(&f).unwrap().len(), 1);
}
