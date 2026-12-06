#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use dealcraft_store::{ContactPatch, Crm, CrmError, LawfulBasis, NewContact, NewOrg, OrgPatch};

fn crm() -> Crm {
    Crm::open_memory().unwrap()
}

fn kinds_since(c: &Crm, since: i64) -> Vec<String> {
    c.events_since(since, 100)
        .unwrap()
        .into_iter()
        .map(|e| e.kind)
        .collect()
}

fn org(name: &str, domain: Option<&str>) -> NewOrg {
    NewOrg {
        name: name.into(),
        domain: domain.map(Into::into),
        ..Default::default()
    }
}

fn contact(first: &str, last: &str, email: Option<&str>) -> NewContact {
    NewContact {
        first_name: first.into(),
        last_name: last.into(),
        email: email.map(Into::into),
        ..Default::default()
    }
}

#[test]
fn owner_upsert_and_deactivate() {
    let mut c = crm();
    let o = c
        .owner_upsert("alice", "Alice Mocky", "user:alice")
        .unwrap();
    assert!(o.active);
    let o = c.owner_upsert("alice", "Alice M.", "user:alice").unwrap();
    assert_eq!(o.display, "Alice M.");
    let o = c.owner_set_active("alice", false, "user:joe").unwrap();
    assert!(!o.active);
    assert_eq!(c.owner_list().unwrap().len(), 1);
    assert!(matches!(
        c.owner_upsert("Bad Name", "x", "t"),
        Err(CrmError::Invalid(_))
    ));
}

#[test]
fn org_domain_unique_case_insensitive() {
    let mut c = crm();
    let o = c
        .org_add(&org("Mock GmbH", Some("Mock.Example")), "t")
        .unwrap();
    assert_eq!(o.domain.as_deref(), Some("mock.example"));
    match c.org_add(&org("Other", Some("mock.example")), "t") {
        Err(CrmError::Invalid(m)) => assert!(m.contains("exists"), "{m}"),
        other => panic!("{other:?}"),
    }
    assert!(matches!(
        c.org_add(&org("Bad", Some("https://x.example/path")), "t"),
        Err(CrmError::Invalid(_))
    ));
    assert_eq!(c.org_find("mock").unwrap().len(), 1);
    assert_eq!(c.org_find("mock.example").unwrap().len(), 1);
    assert!(c.org_by_domain("MOCK.example").unwrap().is_some());
}

#[test]
fn contact_email_unique_and_lowercased() {
    let mut c = crm();
    let p = c
        .contact_add(&contact("Joe", "Mocky", Some("Joe@Mock.Example")), "t")
        .unwrap();
    assert_eq!(p.email.as_deref(), Some("joe@mock.example"));
    assert!(matches!(
        c.contact_add(&contact("J", "M", Some("joe@mock.example")), "t"),
        Err(CrmError::Invalid(_))
    ));
    assert!(c.contact_by_email("JOE@mock.example").unwrap().is_some());
    assert_eq!(p.lawful_basis, LawfulBasis::LegitimateInterest);
}

#[test]
fn contact_autolinks_org_by_domain() {
    let mut c = crm();
    let o = c
        .org_add(&org("Mockingbird", Some("mockingbird.example")), "t")
        .unwrap();
    let p = c
        .contact_add(
            &contact("Anna", "Mockinger", Some("anna@mockingbird.example")),
            "t",
        )
        .unwrap();
    assert_eq!(p.org_id, Some(o.id));
    assert_eq!(c.contact_list(Some(o.id)).unwrap().len(), 1);
}

#[test]
fn stale_version_conflicts() {
    let mut c = crm();
    let o = c.org_add(&org("Mock", None), "user:joe").unwrap();
    let patch = OrgPatch {
        notes: Some("first".into()),
        ..Default::default()
    };
    let o2 = c.org_update(o.id, 1, &patch, "user:alice").unwrap();
    assert_eq!(o2.version, 2);
    match c.org_update(o.id, 1, &patch, "user:bob") {
        Err(CrmError::Conflict {
            current,
            changed_by,
        }) => {
            assert_eq!(current["version"], 2);
            assert_eq!(changed_by, "user:alice");
        }
        other => panic!("{other:?}"),
    }
    let p = c.contact_add(&contact("A", "B", None), "user:joe").unwrap();
    let cp = ContactPatch {
        role: Some(Some("CEO".into())),
        ..Default::default()
    };
    c.contact_update(p.id, 1, &cp, "user:alice").unwrap();
    assert!(matches!(
        c.contact_update(p.id, 1, &cp, "user:bob"),
        Err(CrmError::Conflict { .. })
    ));
    assert!(matches!(
        c.org_update(999, 1, &patch, "t"),
        Err(CrmError::NotFound(_))
    ));
}

#[test]
fn owner_must_exist_and_be_active() {
    let mut c = crm();
    let mut o = org("Mock", None);
    o.owner = Some("ghost".into());
    assert!(matches!(c.org_add(&o, "t"), Err(CrmError::Invalid(_))));
    c.owner_upsert("alice", "Alice", "t").unwrap();
    c.owner_set_active("alice", false, "t").unwrap();
    o.owner = Some("alice".into());
    assert!(matches!(c.org_add(&o, "t"), Err(CrmError::Invalid(_))));
    c.owner_set_active("alice", true, "t").unwrap();
    assert_eq!(c.org_add(&o, "t").unwrap().owner.as_deref(), Some("alice"));
}

#[test]
fn invalid_email_refused() {
    let mut c = crm();
    for bad in ["x", "a@b", "@mock.example", "a b@mock.example"] {
        assert!(
            matches!(
                c.contact_add(&contact("A", "B", Some(bad)), "t"),
                Err(CrmError::Invalid(_))
            ),
            "{bad}"
        );
    }
    assert!(matches!(
        c.contact_add(&contact("", "", None), "t"),
        Err(CrmError::Invalid(_))
    ));
}

#[test]
fn writes_record_events() {
    let mut c = crm();
    let start = c.last_event_id().unwrap();
    c.owner_upsert("alice", "Alice", "t").unwrap();
    let o = c.org_add(&org("Mock", None), "t").unwrap();
    c.org_update(
        o.id,
        1,
        &OrgPatch {
            notes: Some("n".into()),
            ..Default::default()
        },
        "t",
    )
    .unwrap();
    let p = c.contact_add(&contact("A", "B", None), "t").unwrap();
    c.contact_update(
        p.id,
        1,
        &ContactPatch {
            role: Some(None),
            ..Default::default()
        },
        "t",
    )
    .unwrap();
    assert_eq!(
        kinds_since(&c, start),
        [
            "owner.upserted",
            "org.added",
            "org.updated",
            "contact.added",
            "contact.updated"
        ]
    );
}
