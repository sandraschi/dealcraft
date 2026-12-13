#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use dealcraft_store::{
    ActivityFilter, Crm, CrmError, MailIn, MailLogged, NewContact, NewDeal, NewLead, NewOrg,
};

struct Fx {
    c: Crm,
    hannes: i64,
    deal: i64,
}

fn fx() -> Fx {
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
    let hannes = c
        .contact_add(
            &NewContact {
                org_id: Some(org.id),
                first_name: "Hannes".into(),
                last_name: "Mockinger".into(),
                email: Some("hannes@mock-software.example".into()),
                ..Default::default()
            },
            "user:joe",
        )
        .unwrap()
        .id;
    let deal = c
        .deal_add(
            &NewDeal {
                title: "Wartung".into(),
                org_id: Some(org.id),
                contact_id: Some(hannes),
                ..Default::default()
            },
            "user:joe",
        )
        .unwrap()
        .id;
    Fx { c, hannes, deal }
}

fn mail(id: &str, from: &str, to: &[&str]) -> MailIn {
    MailIn {
        message_id: id.into(),
        at: "2026-12-04T09:15:00Z".into(),
        from: from.into(),
        to: to.iter().map(|s| s.to_string()).collect(),
        subject: "Re: Angebot".into(),
        path: Some("inbox/1.eml".into()),
    }
}

#[test]
fn logs_inbound_to_contact_and_open_deal() {
    let mut f = fx();
    let r =
        f.c.mail_log(
            &mail("<a@x>", "Hannes@Mock-Software.example", &["joe@us.example"]),
            "user:joe",
        )
        .unwrap();
    let MailLogged::Logged {
        activity_id,
        contact_id,
        deal_id,
    } = r
    else {
        panic!("{r:?}")
    };
    assert_eq!(contact_id, f.hannes);
    assert_eq!(deal_id, Some(f.deal));
    let a = f.c.activity_get(activity_id).unwrap();
    assert!(a.done);
    assert_eq!(a.subject, "Re: Angebot");
    assert_eq!(a.deal_id, Some(f.deal));
    let rows = f.c.mail_list(Some(f.hannes), None).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].direction, "in");
    assert_eq!(rows[0].to, vec!["joe@us.example".to_string()]);
}

#[test]
fn outbound_when_sender_unknown() {
    let mut f = fx();
    f.c.mail_log(
        &mail("<b@x>", "joe@us.example", &["hannes@mock-software.example"]),
        "user:joe",
    )
    .unwrap();
    let rows = f.c.mail_list(None, Some(f.deal)).unwrap();
    assert_eq!(rows[0].direction, "out");
}

#[test]
fn duplicate_message_id() {
    let mut f = fx();
    let m = mail("<c@x>", "hannes@mock-software.example", &[]);
    f.c.mail_log(&m, "user:joe").unwrap();
    assert_eq!(f.c.mail_log(&m, "user:joe").unwrap(), MailLogged::Duplicate);
    let acts =
        f.c.activity_list(
            &ActivityFilter {
                include_done: true,
                ..Default::default()
            },
            chrono::Local::now().date_naive(),
        )
        .unwrap();
    assert_eq!(acts.len(), 1);
}

#[test]
fn unmatched_address() {
    let mut f = fx();
    let r =
        f.c.mail_log(
            &mail("<d@x>", "nobody@else.example", &["not an address"]),
            "user:joe",
        )
        .unwrap();
    assert_eq!(r, MailLogged::Unmatched);
    assert!(f.c.mail_list(None, None).unwrap().is_empty());
}

#[test]
fn erase_contact_deletes_mail_log() {
    let mut f = fx();
    f.c.mail_log(
        &mail("<e@x>", "hannes@mock-software.example", &[]),
        "user:joe",
    )
    .unwrap();
    let export = f.c.gdpr_export_contact(f.hannes).unwrap();
    assert_eq!(export["mail"].as_array().unwrap().len(), 1);
    let r = f.c.gdpr_erase_contact(f.hannes, "user:joe").unwrap();
    assert_eq!(r["mail_deleted"], 1);
    assert!(f.c.mail_list(None, None).unwrap().is_empty());
}

#[test]
fn erase_matches_whole_addresses_only() {
    // Regression: erasing ann@ used instr(to_addrs, 'ann@...') and also
    // deleted mail to joann@, and history scrubbing matched by substring.
    let mut f = fx();
    let add = |c: &mut Crm, first: &str, email: &str| {
        c.contact_add(
            &NewContact {
                first_name: first.into(),
                last_name: "Mocky".into(),
                email: Some(email.into()),
                ..Default::default()
            },
            "user:joe",
        )
        .unwrap()
        .id
    };
    let ann = add(&mut f.c, "Ann", "ann@firma.example");
    let joann = add(&mut f.c, "Joann", "joann@firma.example");
    // Sent to Joann only: must survive.
    f.c.mail_log(
        &mail("<j1@x>", "joe@us.example", &["joann@firma.example"]),
        "user:joe",
    )
    .unwrap();
    // From Joann, Ann in copy: names Ann, must go.
    f.c.mail_log(
        &mail(
            "<j2@x>",
            "joann@firma.example",
            &["joe@us.example", "Ann@Firma.example"],
        ),
        "user:joe",
    )
    .unwrap();
    // Ann's own mail: must go.
    f.c.mail_log(
        &mail("<a1@x>", "ann@firma.example", &["joe@us.example"]),
        "user:joe",
    )
    .unwrap();
    assert_eq!(f.c.mail_list(None, None).unwrap().len(), 3);

    let r = f.c.gdpr_erase_contact(ann, "user:joe").unwrap();
    assert_eq!(r["mail_deleted"], 2);
    let left = f.c.mail_list(None, None).unwrap();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].message_id, "<j1@x>");
    assert_eq!(left[0].to, vec!["joann@firma.example".to_string()]);

    // Joann and her history are untouched.
    assert_eq!(
        f.c.contact_get(joann).unwrap().email.as_deref(),
        Some("joann@firma.example")
    );
    let joann_history =
        f.c.events_since(0, 10_000)
            .unwrap()
            .into_iter()
            .filter(|e| e.payload.to_string().contains("joann@firma.example"))
            .count();
    assert!(joann_history > 0);
}

#[test]
fn send_tasks_flag_roundtrip() {
    let mut f = fx();
    let p = f.c.pipeline_list().unwrap().remove(0);
    assert!(!p.send_tasks);
    let p = f.c.pipeline_set_send_tasks(p.id, true, "user:joe").unwrap();
    assert!(p.send_tasks);
    assert!(matches!(
        f.c.pipeline_set_send_tasks(999, true, "user:joe"),
        Err(CrmError::NotFound(_))
    ));
}

#[test]
fn once_per_event_dedupes_and_rolls_back() {
    let mut f = fx();
    let lead = |title: &str| NewLead {
        title: title.into(),
        ..Default::default()
    };
    let first =
        f.c.once_per_event("ev-1", "form.submitted", |c| {
            c.lead_add(&lead("Web 1"), "bus:formcraft")
        })
        .unwrap();
    assert!(first.is_some());
    let again =
        f.c.once_per_event("ev-1", "form.submitted", |c| {
            c.lead_add(&lead("Web 1"), "bus:formcraft")
        })
        .unwrap();
    assert!(again.is_none());
    assert!(f.c.bus_seen("ev-1").unwrap());
    // a failing write leaves neither the row nor the seen mark
    let bad = f.c.once_per_event("ev-2", "form.submitted", |c| {
        c.lead_add(&lead("Web 2"), "bus:formcraft")?;
        c.lead_add(&lead(""), "bus:formcraft")
    });
    assert!(bad.is_err());
    assert!(!f.c.bus_seen("ev-2").unwrap());
    assert_eq!(f.c.lead_list(None, None).unwrap().len(), 1);
}
