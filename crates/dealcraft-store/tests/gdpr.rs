#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use dealcraft_store::{ActivityKind, Crm, CrmError, NewActivity, NewContact, NewDeal, NewLead};

fn payloads_containing(c: &Crm, needle: &str) -> usize {
    c.events_since(0, 10_000)
        .unwrap()
        .iter()
        .filter(|e| {
            e.payload
                .to_string()
                .to_lowercase()
                .contains(&needle.to_lowercase())
        })
        .count()
}

fn setup() -> (Crm, i64, Vec<i64>, i64, i64) {
    let mut c = Crm::open_memory().unwrap();
    let p = c
        .contact_add(
            &NewContact {
                first_name: "Hannes".into(),
                last_name: "Mockinger".into(),
                email: Some("hannes@mockinger.example".into()),
                ..Default::default()
            },
            "t",
        )
        .unwrap();
    let deals: Vec<i64> = (0..2)
        .map(|i| {
            c.deal_add(
                &NewDeal {
                    title: format!("D{i}"),
                    contact_id: Some(p.id),
                    ..Default::default()
                },
                "t",
            )
            .unwrap()
            .id
        })
        .collect();
    let only_contact = c
        .activity_add(
            &NewActivity {
                kind: ActivityKind::Call,
                subject: "private chat".into(),
                contact_id: Some(p.id),
                ..Default::default()
            },
            "t",
        )
        .unwrap()
        .id;
    let with_deal = c
        .activity_add(
            &NewActivity {
                kind: ActivityKind::Meeting,
                subject: "demo".into(),
                contact_id: Some(p.id),
                deal_id: Some(deals[0]),
                ..Default::default()
            },
            "t",
        )
        .unwrap()
        .id;
    c.activity_add(
        &NewActivity {
            kind: ActivityKind::Task,
            subject: "send offer".into(),
            deal_id: Some(deals[1]),
            ..Default::default()
        },
        "t",
    )
    .unwrap();
    (c, p.id, deals, only_contact, with_deal)
}

#[test]
fn export_contains_everything() {
    let (c, pid, _, _, _) = setup();
    let x = c.gdpr_export_contact(pid).unwrap();
    assert_eq!(x["contact"]["email"], "hannes@mockinger.example");
    assert_eq!(x["deals"].as_array().unwrap().len(), 2);
    assert_eq!(x["activities"].as_array().unwrap().len(), 2);
    let kinds: Vec<&str> = x["history"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["kind"].as_str())
        .collect();
    assert!(kinds.contains(&"contact.added"), "{kinds:?}");
}

#[test]
fn erase_contact() {
    let (mut c, pid, deals, only_contact, with_deal) = setup();
    assert!(payloads_containing(&c, "hannes@mockinger.example") > 0);
    let r = c.gdpr_erase_contact(pid, "user:joe").unwrap();
    assert_eq!(r["activities_deleted"], 1);
    assert_eq!(r["deals_unlinked"], 2);
    assert!(matches!(c.contact_get(pid), Err(CrmError::NotFound(_))));
    assert!(matches!(
        c.activity_get(only_contact),
        Err(CrmError::NotFound(_))
    ));
    assert_eq!(c.activity_get(with_deal).unwrap().contact_id, None);
    for d in deals {
        assert_eq!(c.deal_get(d).unwrap().contact_id, None);
    }
    assert_eq!(payloads_containing(&c, "hannes@mockinger.example"), 0);
    assert_eq!(payloads_containing(&c, "Hannes Mockinger"), 0);
    let last = c.events_since(0, 10_000).unwrap().pop().unwrap();
    assert_eq!(last.kind, "contact.erased");
    assert_eq!(last.payload, serde_json::json!({}));
}

#[test]
fn erase_lead_same_rules() {
    let mut c = Crm::open_memory().unwrap();
    let l = c
        .lead_add(
            &NewLead {
                title: "Fair contact".into(),
                person_name: Some("Joe Mocky".into()),
                email: Some("joe@mocky.example".into()),
                ..Default::default()
            },
            "t",
        )
        .unwrap();
    let a = c
        .activity_add(
            &NewActivity {
                kind: ActivityKind::Call,
                subject: "call back".into(),
                lead_id: Some(l.id),
                ..Default::default()
            },
            "t",
        )
        .unwrap();
    let x = c.gdpr_export_lead(l.id).unwrap();
    assert_eq!(x["lead"]["email"], "joe@mocky.example");
    assert_eq!(x["activities"].as_array().unwrap().len(), 1);
    c.gdpr_erase_lead(l.id, "t").unwrap();
    assert!(matches!(c.lead_get(l.id), Err(CrmError::NotFound(_))));
    assert!(matches!(c.activity_get(a.id), Err(CrmError::NotFound(_))));
    assert_eq!(payloads_containing(&c, "joe@mocky.example"), 0);
    assert_eq!(payloads_containing(&c, "Joe Mocky"), 0);
}

#[test]
fn erase_unknown_is_not_found() {
    let mut c = Crm::open_memory().unwrap();
    assert!(matches!(
        c.gdpr_erase_contact(42, "t"),
        Err(CrmError::NotFound(_))
    ));
    assert!(matches!(
        c.gdpr_erase_lead(42, "t"),
        Err(CrmError::NotFound(_))
    ));
    assert!(matches!(
        c.gdpr_export_contact(42),
        Err(CrmError::NotFound(_))
    ));
}
