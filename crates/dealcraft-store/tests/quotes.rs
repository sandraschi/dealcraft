#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use chrono::NaiveDate;
use dealcraft_store::{quote_totals, Crm, CrmError, NewDeal, NewOrg, NewQuoteLine, QuoteStatus};

fn d(y: i32, m: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, day).unwrap()
}

fn line(desc: &str, qty_milli: i64, unit: i64, vat: i64) -> NewQuoteLine {
    NewQuoteLine {
        description: desc.into(),
        qty_milli,
        unit_cents: unit,
        vat_pct: vat,
    }
}

fn setup() -> (Crm, i64) {
    let mut c = Crm::open_memory().unwrap();
    let org = c
        .org_add(
            &NewOrg {
                name: "Mock Software GmbH".into(),
                ..Default::default()
            },
            "user:joe",
        )
        .unwrap();
    let deal = c
        .deal_add(
            &NewDeal {
                title: "Wartung".into(),
                org_id: Some(org.id),
                ..Default::default()
            },
            "user:joe",
        )
        .unwrap();
    (c, deal.id)
}

#[test]
fn totals_round_per_rate_group() {
    let t = quote_totals(
        &[line("A", 2000, 150_000, 20), line("B", 1000, 9_990, 10)],
        500,
    );
    assert_eq!(t.net_cents, 309_990);
    assert_eq!(t.discount_cents, 15_500);
    assert_eq!(t.vat_cents, 57_949);
    assert_eq!(t.gross_cents, 352_439);
    assert_eq!(t.by_rate, vec![(10, 9_490, 949), (20, 285_000, 57_000)]);
}

#[test]
fn fractional_quantity_rounds_half_up() {
    let t = quote_totals(&[line("Stunden", 1500, 3_333, 20)], 0);
    assert_eq!(t.net_cents, 5_000); // 4999.5 -> 5000
}

#[test]
fn numbers_count_per_year() {
    let (mut c, deal) = setup();
    let today = d(2026, 12, 7);
    let a = c.quote_create(deal, None, today, "user:joe").unwrap();
    let b = c.quote_create(deal, None, today, "user:joe").unwrap();
    assert_eq!(a.number, "Q-2026-001");
    assert_eq!(b.number, "Q-2026-002");
    let n = c
        .quote_create(deal, None, d(2027, 1, 2), "user:joe")
        .unwrap();
    assert_eq!(n.number, "Q-2027-001");
    assert_eq!(a.revision, 1);
    assert_eq!(a.status, QuoteStatus::Draft);
    assert_eq!(a.currency, "EUR");
}

#[test]
fn send_needs_lines_and_validity() {
    let (mut c, deal) = setup();
    let today = d(2026, 12, 7);
    let q = c.quote_create(deal, None, today, "user:joe").unwrap();
    let e = c
        .quote_send(q.id, today, q.version, "user:joe")
        .unwrap_err();
    assert!(
        matches!(e, CrmError::Invalid(ref m) if m.contains("line")),
        "{e}"
    );
    let q = c
        .quote_line_add(q.id, &line("A", 1000, 100, 20), q.version, "user:joe")
        .unwrap();
    let e = c
        .quote_send(q.id, today, q.version, "user:joe")
        .unwrap_err();
    assert!(
        matches!(e, CrmError::Invalid(ref m) if m.contains("valid")),
        "{e}"
    );
    let q = c
        .quote_set(
            q.id,
            None,
            Some(Some(d(2026, 12, 31))),
            None,
            q.version,
            "user:joe",
        )
        .unwrap();
    let q = c.quote_send(q.id, today, q.version, "user:joe").unwrap();
    assert_eq!(q.status, QuoteStatus::Sent);
    assert_eq!(q.sent_on, Some(today));
}

fn sent_quote(c: &mut Crm, deal: i64, today: NaiveDate, valid: NaiveDate) -> i64 {
    let q = c
        .quote_create(deal, Some(valid), today, "user:joe")
        .unwrap();
    let q = c
        .quote_line_add(q.id, &line("A", 1000, 100_000, 20), q.version, "user:joe")
        .unwrap();
    c.quote_send(q.id, today, q.version, "user:joe").unwrap().id
}

#[test]
fn lines_locked_after_send() {
    let (mut c, deal) = setup();
    let today = d(2026, 12, 7);
    let id = sent_quote(&mut c, deal, today, d(2026, 12, 31));
    let q = c.quote_get(id, today).unwrap();
    let e = c
        .quote_line_add(id, &line("B", 1000, 1, 20), q.version, "user:joe")
        .unwrap_err();
    assert!(
        matches!(e, CrmError::Invalid(ref m) if m.contains("revise")),
        "{e}"
    );
    let e = c
        .quote_line_remove(id, q.lines[0].id, q.version, "user:joe")
        .unwrap_err();
    assert!(matches!(e, CrmError::Invalid(_)));
}

#[test]
fn stale_version_conflicts() {
    let (mut c, deal) = setup();
    let today = d(2026, 12, 7);
    let q = c.quote_create(deal, None, today, "user:joe").unwrap();
    c.quote_line_add(q.id, &line("A", 1000, 1, 20), q.version, "user:joe")
        .unwrap();
    let e = c
        .quote_line_add(q.id, &line("B", 1000, 1, 20), q.version, "user:ann")
        .unwrap_err();
    assert!(matches!(e, CrmError::Conflict { .. }));
}

#[test]
fn expired_is_computed_and_refused_on_accept() {
    let (mut c, deal) = setup();
    let id = sent_quote(&mut c, deal, d(2026, 12, 1), d(2026, 12, 5));
    let later = d(2026, 12, 7);
    let q = c.quote_get(id, later).unwrap();
    assert_eq!(q.status, QuoteStatus::Expired);
    let e = c
        .quote_decide(id, true, later, q.version, "user:joe")
        .unwrap_err();
    assert!(
        matches!(e, CrmError::Invalid(ref m) if m.contains("expired")),
        "{e}"
    );
    // still in time on the last valid day
    let q = c.quote_get(id, d(2026, 12, 5)).unwrap();
    let q = c
        .quote_decide(id, true, d(2026, 12, 5), q.version, "user:joe")
        .unwrap();
    assert_eq!(q.status, QuoteStatus::Accepted);
    assert_eq!(q.decided_on, Some(d(2026, 12, 5)));
}

#[test]
fn reject_and_only_sent_can_be_decided() {
    let (mut c, deal) = setup();
    let today = d(2026, 12, 7);
    let q = c.quote_create(deal, None, today, "user:joe").unwrap();
    assert!(c
        .quote_decide(q.id, false, today, q.version, "user:joe")
        .is_err());
    let id = sent_quote(&mut c, deal, today, d(2026, 12, 31));
    let q = c.quote_get(id, today).unwrap();
    let q = c
        .quote_decide(id, false, today, q.version, "user:joe")
        .unwrap();
    assert_eq!(q.status, QuoteStatus::Rejected);
}

#[test]
fn revise_supersedes_and_keeps_number() {
    let (mut c, deal) = setup();
    let today = d(2026, 12, 7);
    let id = sent_quote(&mut c, deal, today, d(2026, 12, 31));
    let old = c.quote_get(id, today).unwrap();
    let new = c.quote_revise(id, today, "user:joe").unwrap();
    assert_eq!(new.number, old.number);
    assert_eq!(new.revision, 2);
    assert_eq!(new.status, QuoteStatus::Draft);
    assert_eq!(new.lines.len(), 1);
    assert_eq!(new.totals, old.totals);
    assert_eq!(
        c.quote_get(id, today).unwrap().status,
        QuoteStatus::Superseded
    );
    assert!(
        c.quote_revise(new.id, today, "user:joe").is_err(),
        "drafts are edited, not revised"
    );
    let all = c.quote_list(Some(deal), today).unwrap();
    assert_eq!(all.len(), 2);
}

#[test]
fn line_validation() {
    let (mut c, deal) = setup();
    let today = d(2026, 12, 7);
    let q = c.quote_create(deal, None, today, "user:joe").unwrap();
    for bad in [
        line("A", 1000, 1, 19),
        line("", 1000, 1, 20),
        line("A", 0, 1, 20),
        line("A", 1000, -1, 20),
    ] {
        assert!(c.quote_line_add(q.id, &bad, q.version, "user:joe").is_err());
    }
    assert!(c
        .quote_set(q.id, Some(10_001), None, None, q.version, "user:joe")
        .is_err());
}
