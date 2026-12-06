#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use dealcraft_store::{
    ActivityKind, Convert, Crm, CrmError, LeadStatus, NewActivity, NewContact, NewLead, NewOrg,
};

fn crm() -> Crm {
    Crm::open_memory().unwrap()
}

fn lead(title: &str) -> NewLead {
    NewLead {
        title: title.into(),
        ..Default::default()
    }
}

#[test]
fn round_robin_assigns_in_turn() {
    let mut c = crm();
    for h in ["a", "b", "c"] {
        c.owner_upsert(h, h, "t").unwrap();
    }
    let owners: Vec<String> = (0..4)
        .map(|i| {
            c.lead_add(&lead(&format!("L{i}")), "t")
                .unwrap()
                .owner
                .unwrap()
        })
        .collect();
    assert_eq!(owners, ["a", "b", "c", "a"]);
    c.owner_set_active("b", false, "t").unwrap();
    let next: Vec<String> = (0..2)
        .map(|i| {
            c.lead_add(&lead(&format!("M{i}")), "t")
                .unwrap()
                .owner
                .unwrap()
        })
        .collect();
    assert_eq!(next, ["c", "a"]);
    let mut explicit = lead("Mine");
    explicit.owner = Some("c".into());
    assert_eq!(
        c.lead_add(&explicit, "t").unwrap().owner.as_deref(),
        Some("c")
    );
}

#[test]
fn no_owners_leaves_unassigned() {
    let mut c = crm();
    assert_eq!(c.lead_add(&lead("L"), "t").unwrap().owner, None);
}

#[test]
fn convert_creates_org_contact_deal() {
    let mut c = crm();
    let l = c
        .lead_add(
            &NewLead {
                title: "Website relaunch".into(),
                person_name: Some("Hannes Mockinger".into()),
                org_name: Some("Mockinger KG".into()),
                email: Some("hannes@mockinger.example".into()),
                ..Default::default()
            },
            "t",
        )
        .unwrap();
    let act = c
        .activity_add(
            &NewActivity {
                kind: ActivityKind::Call,
                subject: "Intro call".into(),
                lead_id: Some(l.id),
                ..Default::default()
            },
            "t",
        )
        .unwrap();
    let conv = c
        .lead_convert(
            l.id,
            l.version,
            &Convert {
                value_cents: 500_000,
                ..Default::default()
            },
            "t",
        )
        .unwrap();
    assert!(!conv.reused_org && !conv.reused_contact);
    let org = conv.org.unwrap();
    let contact = conv.contact.unwrap();
    assert_eq!(org.name, "Mockinger KG");
    assert_eq!(org.domain.as_deref(), Some("mockinger.example"));
    assert_eq!(
        (contact.first_name.as_str(), contact.last_name.as_str()),
        ("Hannes", "Mockinger")
    );
    assert_eq!(contact.org_id, Some(org.id));
    assert_eq!(conv.deal.title, "Website relaunch");
    assert_eq!(conv.deal.value_cents, 500_000);
    assert_eq!(conv.deal.contact_id, Some(contact.id));
    let l2 = c.lead_get(l.id).unwrap();
    assert_eq!(l2.status, LeadStatus::Converted);
    assert_eq!(l2.converted_deal_id, Some(conv.deal.id));
    assert_eq!(c.activity_get(act.id).unwrap().deal_id, Some(conv.deal.id));
}

#[test]
fn convert_reuses_existing() {
    let mut c = crm();
    let org = c
        .org_add(
            &NewOrg {
                name: "Mockingbird".into(),
                domain: Some("mockingbird.example".into()),
                ..Default::default()
            },
            "t",
        )
        .unwrap();
    let p = c
        .contact_add(
            &NewContact {
                first_name: "Anna".into(),
                last_name: "Mocky".into(),
                email: Some("anna@mockingbird.example".into()),
                ..Default::default()
            },
            "t",
        )
        .unwrap();
    let l = c
        .lead_add(
            &NewLead {
                title: "Upsell".into(),
                person_name: Some("Anna M.".into()),
                org_name: Some("Mockingbird Ltd".into()),
                email: Some("Anna@Mockingbird.example".into()),
                ..Default::default()
            },
            "t",
        )
        .unwrap();
    let conv = c
        .lead_convert(l.id, l.version, &Convert::default(), "t")
        .unwrap();
    assert!(conv.reused_org && conv.reused_contact);
    assert_eq!(conv.org.unwrap().id, org.id);
    assert_eq!(conv.contact.unwrap().id, p.id);
    assert_eq!(c.org_list().unwrap().len(), 1);
    assert_eq!(c.contact_list(None).unwrap().len(), 1);
}

#[test]
fn convert_twice_refused() {
    let mut c = crm();
    let l = c.lead_add(&lead("L"), "t").unwrap();
    c.lead_convert(l.id, l.version, &Convert::default(), "t")
        .unwrap();
    let l = c.lead_get(l.id).unwrap();
    assert!(matches!(
        c.lead_convert(l.id, l.version, &Convert::default(), "t"),
        Err(CrmError::Invalid(_))
    ));
}

#[test]
fn disqualify_needs_reason_and_blocks_convert() {
    let mut c = crm();
    let l = c.lead_add(&lead("L"), "t").unwrap();
    assert!(matches!(
        c.lead_disqualify(l.id, l.version, "", "t"),
        Err(CrmError::Invalid(_))
    ));
    let l = c
        .lead_disqualify(l.id, l.version, "no budget", "t")
        .unwrap();
    assert_eq!(l.status, LeadStatus::Disqualified);
    assert!(matches!(
        c.lead_convert(l.id, l.version, &Convert::default(), "t"),
        Err(CrmError::Invalid(_))
    ));
    assert_eq!(
        c.lead_list(Some(LeadStatus::Disqualified), None)
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn failed_convert_rolls_back_everything() {
    let mut c = crm();
    let l = c
        .lead_add(
            &NewLead {
                title: "L".into(),
                person_name: Some("Joe Mocky".into()),
                org_name: Some("Mocky AG".into()),
                email: Some("joe@mocky.example".into()),
                ..Default::default()
            },
            "t",
        )
        .unwrap();
    let before = c.last_event_id().unwrap();
    let r = c.lead_convert(
        l.id,
        l.version,
        &Convert {
            pipeline_id: Some(999),
            ..Default::default()
        },
        "t",
    );
    assert!(matches!(r, Err(CrmError::NotFound(_))), "{r:?}");
    assert!(c.org_list().unwrap().is_empty());
    assert!(c.contact_list(None).unwrap().is_empty());
    assert_eq!(c.lead_get(l.id).unwrap().status, LeadStatus::New);
    assert_eq!(c.last_event_id().unwrap(), before);
}

#[test]
fn free_mail_domain_is_not_an_org_domain() {
    let mut c = crm();
    let l = c
        .lead_add(
            &NewLead {
                title: "L".into(),
                person_name: Some("Joe Mocky".into()),
                org_name: Some("Mocky AG".into()),
                email: Some("joe.mocky@gmail.com".into()),
                ..Default::default()
            },
            "t",
        )
        .unwrap();
    let conv = c
        .lead_convert(l.id, l.version, &Convert::default(), "t")
        .unwrap();
    assert_eq!(conv.org.unwrap().domain, None);
}
