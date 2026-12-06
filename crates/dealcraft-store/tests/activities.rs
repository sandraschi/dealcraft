#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use chrono::NaiveDate;
use dealcraft_store::{
    ActivityFilter, ActivityKind, Crm, CrmError, Due, NewActivity, NewDeal, NewLead,
};

fn d(s: &str) -> NaiveDate {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
}

const TODAY: &str = "2026-12-04";

fn crm_with_deal() -> (Crm, i64) {
    let mut c = Crm::open_memory().unwrap();
    let dl = c
        .deal_add(
            &NewDeal {
                title: "Mock".into(),
                ..Default::default()
            },
            "t",
        )
        .unwrap();
    (c, dl.id)
}

fn act(subject: &str, due: Option<&str>, deal: i64) -> NewActivity {
    NewActivity {
        kind: ActivityKind::Task,
        subject: subject.into(),
        due_date: due.map(d),
        deal_id: Some(deal),
        ..Default::default()
    }
}

fn subjects(c: &Crm, due: Due, include_done: bool) -> Vec<String> {
    c.activity_list(
        &ActivityFilter {
            due,
            include_done,
            ..Default::default()
        },
        d(TODAY),
    )
    .unwrap()
    .into_iter()
    .map(|a| a.subject)
    .collect()
}

#[test]
fn activity_needs_link() {
    let mut c = Crm::open_memory().unwrap();
    let a = NewActivity {
        kind: ActivityKind::Call,
        subject: "x".into(),
        ..Default::default()
    };
    assert!(matches!(c.activity_add(&a, "t"), Err(CrmError::Invalid(_))));
    let mut bad_time = act("x", Some(TODAY), 1);
    bad_time.due_time = Some("25:00".into());
    let (mut c, deal) = crm_with_deal();
    bad_time.deal_id = Some(deal);
    assert!(matches!(
        c.activity_add(&bad_time, "t"),
        Err(CrmError::Invalid(_))
    ));
    let note = c
        .activity_add(
            &NewActivity {
                kind: ActivityKind::Note,
                subject: "met at fair".into(),
                deal_id: Some(deal),
                ..Default::default()
            },
            "t",
        )
        .unwrap();
    assert!(note.done, "notes are created done");
}

#[test]
fn due_filters() {
    let (mut c, deal) = crm_with_deal();
    c.activity_add(&act("overdue", Some("2026-12-01"), deal), "t")
        .unwrap();
    c.activity_add(&act("today", Some(TODAY), deal), "t")
        .unwrap();
    c.activity_add(&act("in6", Some("2026-12-10"), deal), "t")
        .unwrap();
    c.activity_add(&act("in7", Some("2026-12-11"), deal), "t")
        .unwrap();
    c.activity_add(&act("undated", None, deal), "t").unwrap();
    let done = c
        .activity_add(&act("done-old", Some("2026-11-01"), deal), "t")
        .unwrap();
    c.activity_done(done.id, done.version, true, d(TODAY), "t")
        .unwrap();

    assert_eq!(subjects(&c, Due::Overdue, false), ["overdue"]);
    assert_eq!(subjects(&c, Due::Today, false), ["today"]);
    assert_eq!(subjects(&c, Due::Week, false), ["today", "in6"]);
    assert_eq!(
        subjects(&c, Due::All, false),
        ["overdue", "today", "in6", "in7", "undated"]
    );
    assert_eq!(subjects(&c, Due::All, true).len(), 6);
}

#[test]
fn no_next_activity() {
    let (mut c, deal) = crm_with_deal();
    let a = c
        .activity_add(&act("call", Some("2026-12-01"), deal), "t")
        .unwrap();
    c.activity_done(a.id, a.version, true, d(TODAY), "t")
        .unwrap();
    assert_eq!(c.deals_without_next_activity(d(TODAY)).unwrap(), [deal]);
    c.activity_add(&act("follow up", Some("2026-12-05"), deal), "t")
        .unwrap();
    assert!(c.deals_without_next_activity(d(TODAY)).unwrap().is_empty());
}

#[test]
fn overdue_undone_does_not_count_as_next() {
    let (mut c, deal) = crm_with_deal();
    c.activity_add(&act("late", Some("2026-12-01"), deal), "t")
        .unwrap();
    assert_eq!(c.deals_without_next_activity(d(TODAY)).unwrap(), [deal]);
    c.activity_add(&act("someday", None, deal), "t").unwrap();
    assert!(c.deals_without_next_activity(d(TODAY)).unwrap().is_empty());
}

#[test]
fn reassign_moves_open_items_only() {
    let mut c = Crm::open_memory().unwrap();
    c.owner_upsert("alice", "Alice", "t").unwrap();
    c.owner_upsert("bob", "Bob", "t").unwrap();
    let mk = |c: &mut Crm, t: &str| {
        c.deal_add(
            &NewDeal {
                title: t.into(),
                owner: Some("alice".into()),
                ..Default::default()
            },
            "t",
        )
        .unwrap()
    };
    let open = mk(&mut c, "open");
    let won = mk(&mut c, "won");
    c.deal_win(won.id, won.version, d(TODAY), "t").unwrap();
    let mut a1 = act("open act", Some(TODAY), open.id);
    a1.owner = Some("alice".into());
    c.activity_add(&a1, "t").unwrap();
    let a2 = c.activity_add(&a1, "t").unwrap();
    c.activity_done(a2.id, a2.version, true, d(TODAY), "t")
        .unwrap();
    c.lead_add(
        &NewLead {
            title: "L".into(),
            owner: Some("alice".into()),
            ..Default::default()
        },
        "t",
    )
    .unwrap();

    let r = c.reassign("alice", "bob", "t").unwrap();
    assert_eq!(r["deals"], 1);
    assert_eq!(r["activities"], 1);
    assert_eq!(r["leads"], 1);
    assert_eq!(c.deal_get(won.id).unwrap().owner.as_deref(), Some("alice"));
    assert_eq!(
        c.activity_get(a2.id).unwrap().owner.as_deref(),
        Some("alice")
    );
    assert!(matches!(
        c.reassign("alice", "ghost", "t"),
        Err(CrmError::Invalid(_))
    ));
}
