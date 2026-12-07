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
        bus: None,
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
            bus: None,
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
        bus: None,
    };
    dealcraft_core::call_tool(&mut other, "deal_move", &json!({ "id": cards[0].id.parse::<i64>().unwrap(), "version": 1, "stage_id": cols[2].id.parse::<i64>().unwrap() })).unwrap();
    let Action::Run { tool, args, .. } = a.board_action(&moved(&cards[0].id, &cols[3].id)).unwrap()
    else {
        panic!()
    };
    let err = a.call(&tool, &args).unwrap_err();
    assert!(err.contains("Changed by user:alice"), "{err}");
}

// ---------- Task 3: lists and detail panels ----------

fn action_for<'a>(acts: &'a [(String, Action)], tool: &str) -> &'a Action {
    acts.iter()
        .map(|(_, a)| a)
        .find(|a| match a {
            Action::Run { tool: t, .. }
            | Action::Confirm { tool: t, .. }
            | Action::Form { tool: t, .. } => t == tool,
            Action::Select(_) => false,
        })
        .unwrap_or_else(|| panic!("no action for {tool}: {acts:?}"))
}

#[test]
fn selecting_rows_opens_detail() {
    let mut a = app(true);
    let picks = [
        (V_DEALS, a.deal_table().1[0].0.clone(), "deal"),
        (V_LEADS, a.lead_table().1[0].0.clone(), "lead"),
        (V_CONTACTS, a.contact_table().1[0].0.clone(), "contact"),
        (V_ORGS, a.org_table().1[0].0.clone(), "org"),
    ];
    for (view, id, kind) in picks {
        let id: i64 = id.parse().unwrap();
        let s = match kind {
            "deal" => Sel::Deal(id),
            "lead" => Sel::Lead(id),
            "contact" => Sel::Contact(id),
            _ => Sel::Org(id),
        };
        a.select_record(s);
        assert!(a.has_detail(view), "{kind}");
        assert!(!a.detail_actions().is_empty(), "{kind}");
    }
    let mut sh = english(Shell::new(a, None));
    sh.view = V_ORGS;
    let mut h = harness(sh);
    h.run_steps(3);
}

#[test]
fn deal_detail_actions_carry_version() {
    let mut a = app(true);
    let id: i64 = a.deal_table().1[0].0.parse().unwrap();
    a.select_record(Sel::Deal(id));
    let acts = a.detail_actions();
    let v = a.detail["deal"]["version"].clone();
    for tool in ["deal_win", "deal_update", "deal_lose"] {
        match action_for(&acts, tool) {
            Action::Run { args, .. } => assert_eq!(args["version"], v),
            Action::Form { prefill, .. } => assert!(
                prefill.contains(&("version".to_string(), v.to_string())),
                "{tool}"
            ),
            other => panic!("{other:?}"),
        }
    }
}

#[test]
fn convert_button_prefills_version() {
    let mut a = app(true);
    let id: i64 = a.lead_table().1[0].0.parse().unwrap();
    a.select_record(Sel::Lead(id));
    match action_for(&a.detail_actions(), "deal_lead_convert") {
        Action::Form { prefill, .. } => {
            assert!(prefill.contains(&("id".to_string(), id.to_string())));
            assert!(prefill.iter().any(|(k, _)| k == "version"));
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn erase_needs_confirmation() {
    let mut a = app(true);
    let id: i64 = a.contact_table().1[0].0.parse().unwrap();
    a.select_record(Sel::Contact(id));
    match action_for(&a.detail_actions(), "deal_gdpr_erase") {
        Action::Confirm { args, question, .. } => {
            assert_eq!(args["confirm"], true);
            assert_eq!(args["contact"], id);
            assert!(!question.is_empty());
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn long_title_does_not_panic() {
    let mut a = app(false);
    let long = "Very long deal title ".repeat(9); // 189 chars, the store allows 200
    a.call("deal_add", &json!({ "title": long.trim() }))
        .unwrap();
    a.reload().unwrap();
    let id: i64 = a.deal_table().1[0].0.parse().unwrap();
    a.select_record(Sel::Deal(id));
    let mut h = harness(english(Shell::new(a, None)));
    for v in [V_PIPELINE, V_DEALS] {
        h.state_mut().view = v;
        h.run_steps(3);
    }
}

// ---------- Task 4: activities agenda and my work ----------

fn subjects(sec: &[Value]) -> Vec<String> {
    sec.iter()
        .map(|a| a["subject"].as_str().unwrap_or("").to_string())
        .collect()
}

#[test]
fn agenda_sections_from_demo() {
    let mut a = app(true);
    let secs = a.agenda_sections();
    let get = |k: &str| {
        secs.iter()
            .find(|(key, _)| *key == k)
            .map(|(_, v)| subjects(v))
            .unwrap()
    };
    assert_eq!(get("overdue"), ["Follow up on proposal (DEMO)"]);
    assert_eq!(get("today"), ["Demo with the CTO (DEMO)"]);
    assert_eq!(get("week"), ["Send onboarding offer (DEMO)"]);
    assert!(get("later").is_empty());
    a.mine_only = true;
    let mine = a.agenda_sections();
    let today: Vec<String> = mine
        .iter()
        .find(|(k, _)| *k == "today")
        .map(|(_, v)| subjects(v))
        .unwrap();
    assert!(today.is_empty(), "the CTO demo belongs to hannes.mockinger");
}

#[test]
fn checkbox_marks_done() {
    let mut a = app(true);
    let act = a.activities[0].clone();
    let Action::Run { tool, args, .. } = a.done_action(&act) else {
        panic!()
    };
    assert_eq!(tool, "deal_activity_done");
    assert_eq!(args["version"], act["version"]);
    a.call(&tool, &args).unwrap();
    a.reload().unwrap();
    assert!(a.activities.iter().all(|x| x["id"] != act["id"]));
}

#[test]
fn my_work_counts_match_tool() {
    let a = app(true);
    let k = a.my_kpis();
    let len = |key: &str| a.my[key].as_array().map(Vec::len).unwrap_or(0);
    assert_eq!(
        k,
        (
            len("overdue"),
            len("today"),
            len("open_deals"),
            len("new_leads")
        )
    );
    assert_eq!(a.me(), "joe.mocky");
    assert_eq!(k.0, 1, "joe's overdue follow-up");
}

// ---------- Task 5: settings, menus, coverage ----------

#[test]
fn every_tool_has_a_place_in_the_window() {
    craft_biz_ui::coverage::check(&dealcraft_core::tools(), COVERAGE).unwrap();
}

#[test]
fn menus_have_insert_and_commands() {
    let a = app(true);
    let m = a.menus(&craft_biz_ui::app::Frame::idle());
    let titles: Vec<&str> = m.middle.iter().map(|x| x.title.as_str()).collect();
    assert_eq!(titles, ["Insert", "Commands"]);
    let insert: Vec<&str> = m.middle[0].items.iter().map(|i| i.label.as_str()).collect();
    assert!(
        insert.contains(&"New deal") && insert.contains(&"New lead"),
        "{insert:?}"
    );
}

#[test]
fn owner_toggle_and_stage_actions() {
    let a = app(true);
    let joe = a
        .owners
        .iter()
        .find(|o| o["handle"] == "joe.mocky")
        .unwrap()
        .clone();
    match a.owner_toggle_action(&joe) {
        Action::Run { tool, args, .. } => {
            assert_eq!(tool, "deal_owner_active");
            assert_eq!(args, json!({ "handle": "joe.mocky", "active": false }));
        }
        other => panic!("{other:?}"),
    }
    let stage = a.pipelines[0]["stages"][4].clone();
    let acts = a.stage_actions(&stage);
    assert!(matches!(
        action_for(&acts, "deal_stage_update"),
        Action::Form { .. }
    ));
    assert!(matches!(
        action_for(&acts, "deal_stage_delete"),
        Action::Confirm { .. }
    ));
}

#[test]
fn settings_actions_and_history() {
    let a = app(true);
    let acts = a.settings_actions();
    for tool in [
        "deal_owner_upsert",
        "deal_pipeline_add",
        "deal_reassign",
        "deal_gdpr_export",
        "deal_gdpr_erase",
    ] {
        action_for(&acts, tool);
    }
    assert!(
        acts.iter()
            .all(|(_, x)| !matches!(x, Action::Run { tool, .. } if tool == "deal_demo_seed")),
        "demo only on an empty database"
    );
    assert!(!a.history.is_empty());
    assert!(a.history[0]["kind"].is_string());
    let empty = app(false);
    action_for(&empty.settings_actions(), "deal_demo_seed");
}

// ---------- Task 6: team mode ----------

struct Team {
    _handle: craft_host::ServerHandle,
    url: String,
    owner: String,
    _dir: tempfile::TempDir,
}

fn team() -> Team {
    let dir = tempfile::tempdir().unwrap();
    let users = dir.path().join("deal.users.db");
    let owner = craft_host::bootstrap_owner(&users, "joe.mocky")
        .unwrap()
        .unwrap();
    let host = DealHost {
        ctx: Ctx {
            crm: dealcraft_store::Crm::open(&dir.path().join("deal.db")).unwrap(),
            actor: "system".into(),
            today: None,
            bus: None,
        },
        serving: true,
    };
    let handle = craft_host::serve(
        host,
        craft_host::HostConfig {
            bind: "127.0.0.1:0".parse().unwrap(),
            users_db: users,
            data_dir: dir.path().join("host"),
        },
    )
    .unwrap();
    Team {
        url: format!("http://{}", handle.local_addr),
        _handle: handle,
        owner,
        _dir: dir,
    }
}

fn member(t: &Team, name: &str) -> String {
    let mut o = craft_host::client::RemoteSink::new(&t.url, &t.owner).unwrap();
    o.call(
        "host_user_create",
        &json!({ "name": name, "role": "member" }),
    )
    .unwrap()["token"]
        .as_str()
        .unwrap()
        .to_string()
}

#[test]
fn remote_window_shows_team_data() {
    let t = team();
    let mut a = DealApp::remote(&t.url, &member(&t, "alice")).unwrap();
    let mut bob = craft_host::client::RemoteSink::new(&t.url, &member(&t, "bob")).unwrap();
    bob.call("deal_add", &json!({ "title": "Bob's deal" }))
        .unwrap();
    a.reload().unwrap();
    assert_eq!(a.deals[0]["title"], "Bob's deal");
    assert_eq!(a.me(), "alice");
    assert!(a.status_info().contains("as alice"), "{}", a.status_info());
    a.call("deal_add", &json!({ "title": "Alice's deal" }))
        .unwrap();
    a.reload().unwrap();
    let mine = a
        .deals
        .iter()
        .find(|d| d["title"] == "Alice's deal")
        .unwrap();
    assert_eq!(mine["owner"], "alice");
}

#[test]
fn tick_picks_up_teammates_change() {
    let t = team();
    let mut a = DealApp::remote(&t.url, &member(&t, "alice")).unwrap();
    a.reload().unwrap();
    assert!(a.deals.is_empty());
    let mut bob = craft_host::client::RemoteSink::new(&t.url, &member(&t, "bob")).unwrap();
    bob.call("deal_add", &json!({ "title": "Fresh" })).unwrap();
    a.last_tick = None;
    a.tick();
    assert_eq!(
        a.deals.len(),
        1,
        "the tick reloaded after a teammate's change"
    );
}

#[test]
fn offline_banner_and_read_only() {
    let mut a = DealApp::remote("http://127.0.0.1:9", &format!("ch_{}", "a".repeat(64))).unwrap();
    assert!(a.reload().is_err());
    assert!(a.offline.is_some());
    assert_eq!(
        a.call("deal_add", &json!({ "title": "x" })).unwrap_err(),
        READ_ONLY_MSG
    );
    assert!(a.status_info().contains("not reachable"));
    let mut h = harness(english(Shell::new(a, None)));
    for v in 0..VIEWS {
        h.state_mut().view = v;
        h.run_steps(2);
    }
    assert!(h.query_all_by_label_contains("read only").count() >= 1);
}

// ---------- Tier 4: quotes, mail, bus ----------

fn labels(acts: &[(String, Action)]) -> Vec<String> {
    acts.iter().map(|(l, _)| l.clone()).collect()
}

fn find<'a>(acts: &'a [(String, Action)], label: &str) -> &'a Action {
    &acts
        .iter()
        .find(|(l, _)| l == label)
        .unwrap_or_else(|| panic!("no {label} in {:?}", labels(acts)))
        .1
}

#[test]
fn quotes_view_lists_and_drives_the_lifecycle() {
    let mut a = app(false);
    let d = a.call("deal_add", &json!({ "title": "Wartung" })).unwrap();
    let q = a
        .call("deal_quote_create", &json!({ "deal_id": d["id"] }))
        .unwrap();
    a.reload().unwrap();
    assert_eq!(a.quotes.len(), 1);
    let (_, rows) = a.quote_table();
    assert_eq!(rows.len(), 1);
    let qid = q["id"].as_i64().unwrap();
    a.select_record(Sel::Quote(qid));
    assert_eq!(a.detail["number"], "Q-2026-001");
    let acts = a.detail_actions();
    let l = labels(&acts);
    for want in ["Add line", "Edit", "Send", "PDF", "E-mail draft"] {
        assert!(l.contains(&want.to_string()), "{want} missing in {l:?}");
    }
    assert!(!l.contains(&"Accept".to_string()));
    // add a line, then send
    a.call(
        "deal_quote_line_add",
        &json!({ "id": qid, "version": a.detail["version"], "description": "Wartung", "unit_price": "100,00" }),
    )
    .unwrap();
    a.reload().unwrap();
    let acts = a.detail_actions();
    assert!(labels(&acts).iter().any(|x| x.starts_with("Remove line")));
    let Action::Run { tool, args, .. } = find(&acts, "Send").clone() else {
        panic!("send is a run")
    };
    a.call(&tool, &args).unwrap();
    a.reload().unwrap();
    let acts = a.detail_actions();
    let l = labels(&acts);
    for want in ["Accept", "Reject", "Revise", "PDF"] {
        assert!(l.contains(&want.to_string()), "{want} missing in {l:?}");
    }
    assert!(!l.contains(&"Add line".to_string()));
    assert!(matches!(find(&acts, "Accept"), Action::Confirm { .. }));
}

#[test]
fn deal_detail_offers_quote_and_contract() {
    let mut a = app(true);
    let id = a.deals[0]["id"].as_i64().unwrap();
    a.select_record(Sel::Deal(id));
    assert!(a.detail["quotes"].is_array(), "deal_show lists quotes");
    assert!(a.detail["mail"].is_array(), "deal_show lists mail");
    let l = labels(&a.detail_actions());
    assert!(l.contains(&"+ Quote".to_string()), "{l:?}");
    assert!(l.contains(&"Request contract".to_string()), "{l:?}");
}

#[test]
fn contact_detail_offers_mail_draft() {
    let mut a = app(true);
    let id = a.contacts[0]["id"].as_i64().unwrap();
    a.select_record(Sel::Contact(id));
    let acts = a.detail_actions();
    let Action::Form { tool, prefill } = find(&acts, "E-mail draft") else {
        panic!("form")
    };
    assert_eq!(tool, "deal_mail_draft");
    assert!(prefill
        .iter()
        .any(|(k, v)| k == "contact_id" && v == &id.to_string()));
    assert!(prefill.iter().any(|(k, v)| k == "out_dir" && !v.is_empty()));
}

#[test]
fn settings_offer_company_mail_bus_and_task_toggle() {
    let a = app(true);
    let l = labels(&a.settings_actions());
    for want in ["Company details", "Log e-mails", "Check inbox"] {
        assert!(l.contains(&want.to_string()), "{want} missing in {l:?}");
    }
    let p = a.pipelines[0].clone();
    let Action::Run { tool, args, .. } = a.send_tasks_action(&p) else {
        panic!("run")
    };
    assert_eq!(tool, "deal_pipeline_send_tasks");
    assert_eq!(args["on"], true);
}

#[test]
fn wiring_and_drain_tool_declared() {
    let a = app(false);
    let (consumed, emitted) = a.wiring();
    let c: Vec<&str> = consumed.iter().map(|x| x.0).collect();
    let e: Vec<&str> = emitted.iter().map(|x| x.0).collect();
    assert_eq!(c, ["form.submitted", "renewal.due", "expansion.requested"]);
    assert_eq!(
        e,
        [
            "deal.won",
            "quote.accepted",
            "contract.requested",
            "task.requested"
        ]
    );
    assert_eq!(a.drain_tool(), Some("deal_inbox_drain"));
}

#[test]
fn demo_has_a_quote_for_the_screenshot() {
    let a = app(true);
    assert!(!a.quotes.is_empty());
    assert_eq!(a.company["name"], "Mocky Consulting OG (DEMO)");
}

#[test]
fn select_by_quote_number_opens_newest_revision() {
    let mut a = app(true);
    let number = a.quotes[0]["number"].as_str().unwrap().to_string();
    a.select(&number);
    assert_eq!(a.sel, Some(Sel::Quote(a.quotes[0]["id"].as_i64().unwrap())));
    a.select("Q-1999-999");
    assert_eq!(
        a.sel,
        Some(Sel::Quote(a.quotes[0]["id"].as_i64().unwrap())),
        "unknown number keeps selection"
    );
}
