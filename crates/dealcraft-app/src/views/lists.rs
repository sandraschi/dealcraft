//! Deals, leads, contacts, organizations and the detail panel.

use super::{money, short};
use crate::{Action, DealApp, Sel};
use craft_biz_ui::app::{search_hit, Frame};
use craft_biz_ui::table::{Cell, Col, Table, TableEvent};
use craft_biz_ui::widgets;
use craft_biz_ui::Tone;
use egui::{RichText, Ui};
use serde_json::{json, Value};

pub(crate) type Rows = Vec<(String, Vec<Cell>)>;

fn s(v: &Value) -> String {
    v.as_str().map(str::to_string).unwrap_or_default()
}

fn id_of(v: &Value) -> String {
    v["id"].as_i64().map(|i| i.to_string()).unwrap_or_default()
}

fn status_tone(st: &str) -> Tone {
    match st {
        "won" | "converted" => Tone::Ok,
        "lost" | "disqualified" => Tone::Danger,
        "qualified" => Tone::Info,
        _ => Tone::Accent,
    }
}

impl DealApp {
    fn org_name(&self, id: &Value) -> String {
        id.as_i64()
            .and_then(|i| self.orgs.iter().find(|o| o["id"].as_i64() == Some(i)))
            .map(|o| s(&o["name"]))
            .unwrap_or_default()
    }

    fn stage_name(&self, id: &Value) -> String {
        let Some(i) = id.as_i64() else {
            return String::new();
        };
        self.pipelines
            .iter()
            .flat_map(|p| p["stages"].as_array().cloned().unwrap_or_default())
            .find(|st| st["id"].as_i64() == Some(i))
            .map(|st| s(&st["name"]))
            .unwrap_or_default()
    }

    pub fn deal_table(&self) -> (Vec<Col>, Rows) {
        let cols = vec![
            Col::new("Deal", 3.0).min(160.0),
            Col::new("Organization", 2.0).prio(2),
            Col::new("Stage", 1.5),
            Col::num("Value", 1.2),
            Col::new("Owner", 1.2).prio(1),
            Col::new("Close", 1.0).prio(1),
            Col::new("Status", 1.0),
        ];
        let rows = self
            .deals
            .iter()
            .map(|d| {
                let st = s(&d["status"]);
                (
                    id_of(d),
                    vec![
                        Cell::Strong(short(&s(&d["title"]), 60)),
                        Cell::Text(self.org_name(&d["org_id"])),
                        Cell::Text(self.stage_name(&d["stage_id"])),
                        Cell::Money(money(
                            d["value_cents"].as_i64().unwrap_or(0),
                            d["currency"].as_str().unwrap_or("EUR"),
                        )),
                        Cell::Person(s(&d["owner"])),
                        Cell::Weak(s(&d["expected_close"])),
                        Cell::Pill(st.clone(), status_tone(&st)),
                    ],
                )
            })
            .collect();
        (cols, rows)
    }

    pub fn lead_table(&self) -> (Vec<Col>, Rows) {
        let cols = vec![
            Col::new("Lead", 3.0).min(160.0),
            Col::new("Person", 2.0),
            Col::new("Organization", 2.0).prio(2),
            Col::new("Source", 1.2).prio(1),
            Col::new("Owner", 1.2),
            Col::new("Status", 1.0),
        ];
        let rows = self
            .leads
            .iter()
            .map(|l| {
                let st = s(&l["status"]);
                (
                    id_of(l),
                    vec![
                        Cell::Strong(short(&s(&l["title"]), 60)),
                        Cell::Text(s(&l["person_name"])),
                        Cell::Text(s(&l["org_name"])),
                        Cell::Weak(s(&l["source"])),
                        Cell::Person(s(&l["owner"])),
                        Cell::Pill(st.clone(), status_tone(&st)),
                    ],
                )
            })
            .collect();
        (cols, rows)
    }

    pub fn contact_table(&self) -> (Vec<Col>, Rows) {
        let cols = vec![
            Col::new("Name", 2.5).min(140.0),
            Col::new("Role", 1.5).prio(2),
            Col::new("Organization", 2.0),
            Col::new("E-mail", 2.5).prio(1),
            Col::new("Phone", 1.5).prio(2),
            Col::new("Basis", 1.3).prio(2),
        ];
        let rows = self
            .contacts
            .iter()
            .map(|c| {
                (
                    id_of(c),
                    vec![
                        Cell::Strong(
                            format!("{} {}", s(&c["first_name"]), s(&c["last_name"]))
                                .trim()
                                .to_string(),
                        ),
                        Cell::Text(s(&c["role"])),
                        Cell::Text(self.org_name(&c["org_id"])),
                        Cell::Mono(s(&c["email"])),
                        Cell::Text(s(&c["phone"])),
                        Cell::Weak(s(&c["lawful_basis"]).replace('_', " ")),
                    ],
                )
            })
            .collect();
        (cols, rows)
    }

    pub fn org_table(&self) -> (Vec<Col>, Rows) {
        let cols = vec![
            Col::new("Organization", 3.0).min(160.0),
            Col::new("Domain", 2.0),
            Col::new("Phone", 1.5).prio(2),
            Col::new("Owner", 1.2),
            Col::num("Open deals", 1.0),
        ];
        let rows = self
            .orgs
            .iter()
            .map(|o| {
                let n = self
                    .deals
                    .iter()
                    .filter(|d| d["org_id"] == o["id"] && d["status"] == "open")
                    .count();
                (
                    id_of(o),
                    vec![
                        Cell::Strong(short(&s(&o["name"]), 60)),
                        Cell::Mono(s(&o["domain"])),
                        Cell::Text(s(&o["phone"])),
                        Cell::Person(s(&o["owner"])),
                        Cell::Text(n.to_string()),
                    ],
                )
            })
            .collect();
        (cols, rows)
    }

    fn activity_actions(&self, acts: &[Value]) -> Vec<(String, Action)> {
        acts.iter()
            .filter(|a| a["done"] != true)
            .map(|a| {
                (
                    format!("Done: {}", s(&a["subject"])),
                    Action::run(
                        "Activity done",
                        "deal_activity_done",
                        json!({ "id": a["id"], "version": a["version"] }),
                    ),
                )
            })
            .collect()
    }

    /// Buttons of the detail panel for the current selection.
    pub fn detail_actions(&self) -> Vec<(String, Action)> {
        let d = &self.detail;
        let mut out: Vec<(String, Action)> = Vec::new();
        let p = |k: &'static str, v: &Value| {
            (
                k,
                match v {
                    Value::String(x) => x.clone(),
                    Value::Null => String::new(),
                    other => other.to_string(),
                },
            )
        };
        match self.sel {
            Some(Sel::Deal(id)) => {
                let deal = &d["deal"];
                let iv = [p("id", &deal["id"]), p("version", &deal["version"])];
                out.push(("Edit".into(), Action::form("deal_update", &iv)));
                out.push((
                    "+ Activity".into(),
                    Action::form("deal_activity_add", &[("deal_id", id.to_string())]),
                ));
                out.push((
                    "+ Quote".into(),
                    Action::run(
                        "Quote created",
                        "deal_quote_create",
                        json!({ "deal_id": id }),
                    ),
                ));
                if deal["status"] != "lost" {
                    out.push((
                        "Request contract".into(),
                        Action::form("deal_contract_request", &[("id", id.to_string())]),
                    ));
                }
                if deal["status"] == "open" {
                    out.push((
                        "Won".into(),
                        Action::run(
                            "Won",
                            "deal_win",
                            json!({ "id": id, "version": deal["version"] }),
                        ),
                    ));
                    out.push(("Lost".into(), Action::form("deal_lose", &iv)));
                    out.push(("Move".into(), Action::form("deal_move", &iv)));
                    let commit = deal["commit"] == true;
                    out.push((
                        if commit { "Uncommit" } else { "Commit" }.into(),
                        Action::run(
                            "Commit",
                            "deal_update",
                            json!({ "id": id, "version": deal["version"], "commit": !commit }),
                        ),
                    ));
                } else {
                    out.push((
                        "Reopen".into(),
                        Action::run(
                            "Reopen",
                            "deal_reopen",
                            json!({ "id": id, "version": deal["version"] }),
                        ),
                    ));
                }
                out.extend(self.activity_actions(
                    d["activities"].as_array().map(Vec::as_slice).unwrap_or(&[]),
                ));
            }
            Some(Sel::Lead(id)) => {
                let l = &d["lead"];
                let iv = [p("id", &l["id"]), p("version", &l["version"])];
                let st = l["status"].as_str().unwrap_or("");
                out.push((
                    "+ Activity".into(),
                    Action::form("deal_activity_add", &[("lead_id", id.to_string())]),
                ));
                if st == "new" || st == "qualified" {
                    out.push(("Edit".into(), Action::form("deal_lead_update", &iv)));
                    if st == "new" {
                        out.push((
                            "Qualify".into(),
                            Action::run(
                                "Qualified",
                                "deal_lead_update",
                                json!({ "id": id, "version": l["version"], "status": "qualified" }),
                            ),
                        ));
                    }
                    out.push((
                        "Convert to deal".into(),
                        Action::form("deal_lead_convert", &iv),
                    ));
                    out.push((
                        "Disqualify".into(),
                        Action::form("deal_lead_disqualify", &iv),
                    ));
                }
                out.push((
                    "GDPR export".into(),
                    Action::Run {
                        label: "GDPR export".into(),
                        tool: "deal_gdpr_export".into(),
                        args: json!({ "lead": id }),
                    },
                ));
                out.push((
                    "GDPR erase".into(),
                    Action::Confirm {
                        question:
                            "Erase this lead and its traces in the history? This cannot be undone."
                                .into(),
                        label: "GDPR erase".into(),
                        tool: "deal_gdpr_erase".into(),
                        args: json!({ "lead": id, "confirm": true }),
                    },
                ));
                out.extend(self.activity_actions(
                    d["activities"].as_array().map(Vec::as_slice).unwrap_or(&[]),
                ));
            }
            Some(Sel::Contact(id)) => {
                let c = &d["contact"];
                let iv = [p("id", &c["id"]), p("version", &c["version"])];
                out.push(("Edit".into(), Action::form("deal_contact_update", &iv)));
                out.push((
                    "+ Activity".into(),
                    Action::form("deal_activity_add", &[("contact_id", id.to_string())]),
                ));
                out.push((
                    "+ Deal".into(),
                    Action::form(
                        "deal_add",
                        &[("contact_id", id.to_string()), p("org_id", &c["org_id"])],
                    ),
                ));
                if !c["email"].is_null() {
                    out.push((
                        "E-mail draft".into(),
                        Action::form(
                            "deal_mail_draft",
                            &[
                                ("contact_id", id.to_string()),
                                ("out_dir", crate::default_out_dir()),
                            ],
                        ),
                    ));
                }
                out.push((
                    "GDPR export".into(),
                    Action::Run {
                        label: "GDPR export".into(),
                        tool: "deal_gdpr_export".into(),
                        args: json!({ "contact": id }),
                    },
                ));
                out.push((
                    "GDPR erase".into(),
                    Action::Confirm {
                        question: "Erase this person, their own activities and their traces in the history? Deals stay. This cannot be undone.".into(),
                        label: "GDPR erase".into(),
                        tool: "deal_gdpr_erase".into(),
                        args: json!({ "contact": id, "confirm": true }),
                    },
                ));
                out.extend(self.activity_actions(
                    d["activities"].as_array().map(Vec::as_slice).unwrap_or(&[]),
                ));
            }
            Some(Sel::Org(id)) => {
                let o = &d["organization"];
                let iv = [p("id", &o["id"]), p("version", &o["version"])];
                out.push(("Edit".into(), Action::form("deal_org_update", &iv)));
                out.push((
                    "+ Contact".into(),
                    Action::form("deal_contact_add", &[("org_id", id.to_string())]),
                ));
                out.push((
                    "+ Deal".into(),
                    Action::form("deal_add", &[("org_id", id.to_string())]),
                ));
                out.push((
                    "+ Activity".into(),
                    Action::form("deal_activity_add", &[("org_id", id.to_string())]),
                ));
                out.extend(self.activity_actions(
                    d["activities"].as_array().map(Vec::as_slice).unwrap_or(&[]),
                ));
            }
            Some(Sel::Quote(_)) => out = self.quote_actions(d),
            None => {}
        }
        out
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn table_page(
    ui: &mut Ui,
    app: &mut DealApp,
    f: &mut Frame,
    title: &str,
    new_tool: &str,
    salt: &str,
    data: (Vec<Col>, Rows),
    mk: fn(i64) -> Sel,
) {
    widgets::page_header(ui, title, "", |ui| {
        if widgets::primary(ui, "+ New").clicked() {
            Action::form(new_tool, &[]).apply(f, app);
        }
    });
    if super::empty_state(ui, app, f, title) {
        return;
    }
    let (cols, rows) = data;
    let rows: Rows = rows
        .into_iter()
        .filter(|(_, cells)| {
            let texts: Vec<String> = cells.iter().map(Cell::text).collect();
            let refs: Vec<&str> = texts.iter().map(String::as_str).collect();
            search_hit(&f.search, &refs)
        })
        .collect();
    let sel = match app.sel {
        Some(Sel::Deal(i))
        | Some(Sel::Lead(i))
        | Some(Sel::Contact(i))
        | Some(Sel::Org(i))
        | Some(Sel::Quote(i)) => Some(i.to_string()),
        None => None,
    };
    for ev in Table::new(salt, &cols, &rows)
        .selected(sel.as_deref())
        .show(ui)
    {
        let (TableEvent::Select(id) | TableEvent::Open(id)) = ev;
        if let Ok(i) = id.parse() {
            Action::Select(mk(i)).apply(f, app);
        }
    }
}

pub fn deals(ui: &mut Ui, app: &mut DealApp, f: &mut Frame) {
    let data = app.deal_table();
    table_page(
        ui,
        app,
        f,
        f.t("Deals", "Deals"),
        "deal_add",
        "deal_deals",
        data,
        Sel::Deal,
    );
}

pub fn leads(ui: &mut Ui, app: &mut DealApp, f: &mut Frame) {
    let data = app.lead_table();
    table_page(
        ui,
        app,
        f,
        f.t("Leads", "Leads"),
        "deal_lead_add",
        "deal_leads",
        data,
        Sel::Lead,
    );
}

pub fn contacts(ui: &mut Ui, app: &mut DealApp, f: &mut Frame) {
    let data = app.contact_table();
    table_page(
        ui,
        app,
        f,
        f.t("Kontakte", "Contacts"),
        "deal_contact_add",
        "deal_contacts",
        data,
        Sel::Contact,
    );
}

pub fn orgs(ui: &mut Ui, app: &mut DealApp, f: &mut Frame) {
    let data = app.org_table();
    table_page(
        ui,
        app,
        f,
        f.t("Organisationen", "Organizations"),
        "deal_org_add",
        "deal_orgs",
        data,
        Sel::Org,
    );
}

fn field(ui: &mut Ui, label: &str, value: &str) {
    if !value.is_empty() {
        widgets::field(ui, label, |ui| {
            ui.label(value).on_hover_text(value);
        });
    }
}

fn activities_list(ui: &mut Ui, acts: &[Value]) {
    widgets::section(ui, "Activities", Some(acts.len()));
    for a in acts {
        let done = a["done"] == true;
        let txt = format!(
            "{} {}  {} {}",
            if done { "\u{2611}" } else { "\u{2610}" },
            s(&a["kind"]),
            short(&s(&a["subject"]), 60),
            s(&a["due_date"])
        );
        ui.label(if done {
            RichText::new(txt).weak()
        } else {
            RichText::new(txt)
        });
    }
}

/// Right-hand panel for the selected record.
pub fn detail(ui: &mut Ui, app: &mut DealApp, f: &mut Frame) -> bool {
    if app.sel.is_none() || app.detail.is_null() {
        return false;
    }
    let d = app.detail.clone();
    egui::ScrollArea::vertical()
        .id_salt("deal_detail")
        .show(ui, |ui| {
            match app.sel {
                Some(Sel::Deal(id)) => {
                    let deal = &d["deal"];
                    ui.heading(format!("D-{id}"));
                    ui.label(RichText::new(s(&deal["title"])).strong())
                        .on_hover_text(s(&deal["title"]));
                    widgets::pill(
                        ui,
                        deal["status"].as_str().unwrap_or(""),
                        status_tone(deal["status"].as_str().unwrap_or("")),
                    );
                    field(
                        ui,
                        "Value",
                        &money(
                            deal["value_cents"].as_i64().unwrap_or(0),
                            deal["currency"].as_str().unwrap_or("EUR"),
                        ),
                    );
                    field(ui, "Stage", &s(&d["stage"]["name"]));
                    field(ui, "Organization", &s(&d["organization"]["name"]));
                    field(
                        ui,
                        "Contact",
                        format!(
                            "{} {}",
                            s(&d["contact"]["first_name"]),
                            s(&d["contact"]["last_name"])
                        )
                        .trim(),
                    );
                    field(ui, "Owner", &s(&deal["owner"]));
                    field(ui, "Expected close", &s(&deal["expected_close"]));
                    field(ui, "Lost reason", &s(&deal["lost_reason"]));
                    if d["next_activity"].is_null() && deal["status"] == "open" {
                        widgets::pill(
                            ui,
                            f.t("Kein n\u{e4}chster Schritt", "No next step"),
                            Tone::Warn,
                        );
                    }
                    widgets::section(ui, "Stage history", None);
                    for h in d["stage_history"].as_array().cloned().unwrap_or_default() {
                        ui.label(format!(
                            "{}  {}  {}",
                            s(&h["at"]).get(..10).unwrap_or(""),
                            app.stage_name(&h["to_stage"]),
                            s(&h["actor"])
                        ));
                    }
                    activities_list(
                        ui,
                        d["activities"].as_array().map(Vec::as_slice).unwrap_or(&[]),
                    );
                    let quotes = d["quotes"].as_array().cloned().unwrap_or_default();
                    widgets::section(ui, f.t("Angebote", "Quotes"), Some(quotes.len()));
                    for q in quotes {
                        let st = s(&q["status"]);
                        ui.horizontal(|ui| {
                            if ui
                                .link(format!("{} rev {}", s(&q["number"]), q["revision"]))
                                .clicked()
                            {
                                if let Some(i) = q["id"].as_i64() {
                                    Action::Select(Sel::Quote(i)).apply(f, app);
                                }
                            }
                            widgets::pill(ui, &st, super::quotes::status_tone(&st));
                            ui.label(money(
                                q["totals"]["gross_cents"].as_i64().unwrap_or(0),
                                q["currency"].as_str().unwrap_or("EUR"),
                            ));
                        });
                    }
                    let mail = d["mail"].as_array().cloned().unwrap_or_default();
                    widgets::section(ui, f.t("E-Mails", "E-mails"), Some(mail.len()));
                    for m in mail {
                        ui.label(format!(
                            "{} {}  {}",
                            if m["direction"] == "in" {
                                "\u{2193}"
                            } else {
                                "\u{2191}"
                            },
                            s(&m["at"]).get(..10).unwrap_or(""),
                            short(&s(&m["subject"]), 50)
                        ))
                        .on_hover_text(s(&m["subject"]));
                    }
                }
                Some(Sel::Quote(_)) => super::quotes::detail_body(ui, f, &d),
                Some(Sel::Lead(_)) => {
                    let l = &d["lead"];
                    ui.heading(s(&l["title"]));
                    widgets::pill(
                        ui,
                        l["status"].as_str().unwrap_or(""),
                        status_tone(l["status"].as_str().unwrap_or("")),
                    );
                    field(ui, "Person", &s(&l["person_name"]));
                    field(ui, "Organization", &s(&l["org_name"]));
                    field(ui, "E-mail", &s(&l["email"]));
                    field(ui, "Phone", &s(&l["phone"]));
                    field(ui, "Source", &s(&l["source"]));
                    field(ui, "Lawful basis", &s(&l["lawful_basis"]).replace('_', " "));
                    field(ui, "Owner", &s(&l["owner"]));
                    field(ui, "Disqualified because", &s(&l["disqualify_reason"]));
                    activities_list(
                        ui,
                        d["activities"].as_array().map(Vec::as_slice).unwrap_or(&[]),
                    );
                }
                Some(Sel::Contact(_)) => {
                    let c = &d["contact"];
                    ui.heading(format!("{} {}", s(&c["first_name"]), s(&c["last_name"])).trim());
                    field(ui, "Role", &s(&c["role"]));
                    field(ui, "Organization", &s(&d["organization"]["name"]));
                    field(ui, "E-mail", &s(&c["email"]));
                    field(ui, "Phone", &s(&c["phone"]));
                    field(ui, "Source", &s(&c["source"]));
                    field(ui, "Lawful basis", &s(&c["lawful_basis"]).replace('_', " "));
                    widgets::section(ui, "Deals", d["deals"].as_array().map(Vec::len));
                    for x in d["deals"].as_array().cloned().unwrap_or_default() {
                        ui.label(format!("D-{}  {}", id_of(&x), short(&s(&x["title"]), 50)));
                    }
                    activities_list(
                        ui,
                        d["activities"].as_array().map(Vec::as_slice).unwrap_or(&[]),
                    );
                }
                Some(Sel::Org(_)) => {
                    let o = &d["organization"];
                    ui.heading(s(&o["name"]));
                    field(ui, "Domain", &s(&o["domain"]));
                    field(ui, "Phone", &s(&o["phone"]));
                    field(ui, "Owner", &s(&o["owner"]));
                    widgets::section(ui, "Contacts", d["contacts"].as_array().map(Vec::len));
                    for x in d["contacts"].as_array().cloned().unwrap_or_default() {
                        ui.label(format!(
                            "{} {}  {}",
                            s(&x["first_name"]),
                            s(&x["last_name"]),
                            s(&x["email"])
                        ));
                    }
                    widgets::section(ui, "Deals", d["deals"].as_array().map(Vec::len));
                    for x in d["deals"].as_array().cloned().unwrap_or_default() {
                        ui.label(format!(
                            "D-{}  {}  {}",
                            id_of(&x),
                            short(&s(&x["title"]), 40),
                            s(&x["status"])
                        ));
                    }
                    activities_list(
                        ui,
                        d["activities"].as_array().map(Vec::as_slice).unwrap_or(&[]),
                    );
                }
                None => {}
            }
            ui.separator();
            let acts = app.detail_actions();
            ui.horizontal_wrapped(|ui| {
                for (label, act) in acts {
                    let danger = label.starts_with("GDPR erase");
                    let clicked = if danger {
                        widgets::danger(ui, &label).clicked()
                    } else {
                        ui.button(short(&label, 40)).clicked()
                    };
                    if clicked {
                        act.apply(f, app);
                    }
                }
            });
        });
    true
}
