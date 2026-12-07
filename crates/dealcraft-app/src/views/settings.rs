//! Settings: team, pipelines and stages, hand-over, GDPR, demo data,
//! history, team host.

use crate::{Action, DealApp};
use craft_biz_ui::app::Frame;
use craft_biz_ui::widgets;
use craft_biz_ui::Tone;
use egui::{RichText, Ui};
use serde_json::{json, Value};

impl DealApp {
    pub fn owner_toggle_action(&self, o: &Value) -> Action {
        let active = o["active"] == true;
        Action::run(
            if active { "Deactivated" } else { "Activated" },
            "deal_owner_active",
            json!({ "handle": o["handle"], "active": !active }),
        )
    }

    pub fn stage_actions(&self, st: &Value) -> Vec<(String, Action)> {
        vec![
            ("Edit".into(), Action::form("deal_stage_update", &[("id", st["id"].to_string())])),
            (
                "Delete".into(),
                Action::Confirm {
                    question: format!(
                        "Delete stage {:?}? Only possible while no deal is in it and none has passed through it.",
                        st["name"].as_str().unwrap_or("")
                    ),
                    label: "Stage deleted".into(),
                    tool: "deal_stage_delete".into(),
                    args: json!({ "id": st["id"] }),
                },
            ),
        ]
    }

    /// Turn task hand-over to taskcraft on or off for a pipeline.
    pub fn send_tasks_action(&self, p: &Value) -> Action {
        let on = p["send_tasks"] == true;
        Action::run(
            if on {
                "Tasks stay here"
            } else {
                "Tasks go to taskcraft"
            },
            "deal_pipeline_send_tasks",
            json!({ "id": p["id"], "on": !on }),
        )
    }

    /// The buttons of the settings page that are not per row.
    pub fn settings_actions(&self) -> Vec<(String, Action)> {
        let c = |k: &str| self.company[k].as_str().unwrap_or("").to_string();
        let mut v = vec![
            (
                "Company details".to_string(),
                Action::form(
                    "deal_company_set",
                    &[
                        ("name", c("name")),
                        ("address", c("address")),
                        ("vat_id", c("vat_id")),
                        ("email", c("email")),
                    ],
                ),
            ),
            (
                "Log e-mails".to_string(),
                Action::form("deal_mail_ingest", &[]),
            ),
            (
                "Check inbox".to_string(),
                Action::run("Inbox checked", "deal_inbox_drain", json!({})),
            ),
            (
                "Add salesperson".to_string(),
                Action::form("deal_owner_upsert", &[]),
            ),
            (
                "Hand over work".to_string(),
                Action::form("deal_reassign", &[]),
            ),
            (
                "New pipeline".to_string(),
                Action::form("deal_pipeline_add", &[]),
            ),
            (
                "GDPR export".to_string(),
                Action::form("deal_gdpr_export", &[]),
            ),
            (
                "GDPR erase".to_string(),
                Action::form("deal_gdpr_erase", &[]),
            ),
        ];
        if let Some(p) = self.pipeline_id {
            v.push((
                "Add stage".to_string(),
                Action::form("deal_stage_add", &[("pipeline_id", p.to_string())]),
            ));
        }
        if self.is_empty_db() {
            v.push((
                "Load demo data".to_string(),
                Action::run("Demo data", "deal_demo_seed", json!({})),
            ));
        }
        v
    }
}

fn buttons(ui: &mut Ui, app: &mut DealApp, f: &mut Frame, acts: Vec<(String, Action)>) {
    ui.horizontal_wrapped(|ui| {
        for (label, act) in acts {
            if ui.button(label).clicked() {
                act.apply(f, app);
            }
        }
    });
}

pub fn show(ui: &mut Ui, app: &mut DealApp, f: &mut Frame) {
    widgets::page_header(ui, f.t("Einstellungen", "Settings"), "", |_| {});
    let acts = app.settings_actions();
    let pick = |want: &[&str]| -> Vec<(String, Action)> {
        acts.iter()
            .filter(|(l, _)| want.contains(&l.as_str()))
            .cloned()
            .collect()
    };
    egui::ScrollArea::vertical().id_salt("deal_settings").show(ui, |ui| {
        // Team host
        widgets::section(ui, f.t("Verbindung", "Connection"), None);
        let info = <DealApp as craft_biz_ui::app::SuiteApp>::status_info(app);
        ui.label(info);
        if !app.is_remote() {
            ui.label(f.t(
                "Lokale Datenbank. F\u{fc}r ein Team: `dealcraft serve` auf einem Rechner, dann DEALCRAFT_SERVER setzen (siehe Hilfe).",
                "Local database. For a team: run `dealcraft serve` on one machine, then set DEALCRAFT_SERVER (see Help).",
            ));
        }
        ui.add_space(8.0);

        // Company
        widgets::section(ui, f.t("Firma (Angebote, Entw\u{fc}rfe)", "Company (quotes, drafts)"), None);
        for k in ["name", "address", "vat_id", "email"] {
            if let Some(v) = app.company[k].as_str() {
                ui.label(v.replace('\n', ", "));
            }
        }
        if app.company["name"].is_null() {
            ui.label(f.t("Noch keine Firmendaten.", "No company details yet."));
        }
        buttons(ui, app, f, pick(&["Company details"]));
        ui.add_space(8.0);

        // Team
        widgets::section(ui, f.t("Team", "Team"), Some(app.owners.len()));
        for o in app.owners.clone() {
            ui.horizontal(|ui| {
                let h = o["handle"].as_str().unwrap_or("");
                widgets::avatar(ui, h, 9.0);
                ui.label(RichText::new(o["display"].as_str().unwrap_or(h)).strong());
                ui.label(h);
                let active = o["active"] == true;
                widgets::pill(ui, if active { "active" } else { "inactive" }, if active { Tone::Ok } else { Tone::Neutral });
                if ui.small_button(if active { f.t("Deaktivieren", "Deactivate") } else { f.t("Aktivieren", "Activate") }).clicked() {
                    app.owner_toggle_action(&o).apply(f, app);
                }
            });
        }
        buttons(ui, app, f, pick(&["Add salesperson", "Hand over work"]));
        ui.add_space(8.0);

        // Pipelines
        widgets::section(ui, f.t("Pipelines und Phasen", "Pipelines and stages"), Some(app.pipelines.len()));
        for p in app.pipelines.clone() {
            ui.horizontal(|ui| {
                ui.label(RichText::new(p["name"].as_str().unwrap_or("")).strong());
                let on = p["send_tasks"] == true;
                let txt = if on {
                    f.t("Aufgaben gehen an taskcraft (aus)", "Tasks go to taskcraft (turn off)")
                } else {
                    f.t("Aufgaben an taskcraft senden", "Send tasks to taskcraft")
                };
                if ui.small_button(txt).clicked() {
                    app.send_tasks_action(&p).apply(f, app);
                }
            });
            for st in p["stages"].as_array().cloned().unwrap_or_default() {
                ui.horizontal(|ui| {
                    ui.label(format!(
                        "  {}. {} ({} %)",
                        st["position"].as_i64().unwrap_or(0) + 1,
                        st["name"].as_str().unwrap_or(""),
                        st["probability"].as_u64().unwrap_or(0)
                    ));
                    for (label, act) in app.stage_actions(&st) {
                        if ui.small_button(label).clicked() {
                            act.apply(f, app);
                        }
                    }
                });
            }
        }
        buttons(ui, app, f, pick(&["New pipeline", "Add stage"]));
        ui.add_space(8.0);

        // Mail and craft bus
        widgets::section(ui, f.t("E-Mail und Craft-Bus", "Mail and craft bus"), Some(app.outbox.len()));
        ui.label(f.t(
            "E-Mails (.eml, Ordner oder Maildir) werden Kontakten per Adresse zugeordnet. dealcraft sendet nie selbst; Entw\u{fc}rfe sind .eml-Dateien.",
            "E-mails (.eml, folder or maildir) are matched to contacts by address. dealcraft never sends; drafts are .eml files.",
        ));
        buttons(ui, app, f, pick(&["Log e-mails", "Check inbox"]));
        for e in app.outbox.clone() {
            let st = e["state"].as_str().unwrap_or("");
            ui.horizontal(|ui| {
                widgets::pill(
                    ui,
                    st,
                    match st {
                        "done" => Tone::Ok,
                        "failed" => Tone::Danger,
                        _ => Tone::Info,
                    },
                );
                ui.label(format!(
                    "{}  {} \u{2192} {}",
                    e["created"].as_str().unwrap_or("").get(..16).unwrap_or(""),
                    e["kind"].as_str().unwrap_or(""),
                    e["target"].as_str().unwrap_or("")
                ))
                .on_hover_text(e["error"].as_str().unwrap_or(""));
            });
        }
        ui.add_space(8.0);

        // GDPR
        widgets::section(ui, f.t("Datenschutz (DSGVO)", "Privacy (GDPR)"), None);
        ui.label(f.t(
            "Auskunft (Art. 15) und L\u{f6}schung (Art. 17) f\u{fc}r Kontakte und Leads. L\u{f6}schen braucht confirm=true und l\u{e4}sst sich nicht r\u{fc}ckg\u{e4}ngig machen.",
            "Access (Art. 15) and erasure (Art. 17) for contacts and leads. Erasing needs confirm=true and cannot be undone.",
        ));
        buttons(ui, app, f, pick(&["GDPR export", "GDPR erase"]));
        ui.add_space(8.0);

        // Demo
        if app.is_empty_db() {
            widgets::section(ui, f.t("Demo-Daten", "Demo data"), None);
            buttons(ui, app, f, pick(&["Load demo data"]));
            ui.add_space(8.0);
        }

        // History
        widgets::section(ui, f.t("Verlauf", "History"), Some(app.history.len()));
        for e in app.history.clone() {
            ui.label(format!(
                "{}  {}  {}  {}",
                e["at"].as_str().unwrap_or("").get(..16).unwrap_or(""),
                e["actor"].as_str().unwrap_or(""),
                e["kind"].as_str().unwrap_or(""),
                e["entity_id"].as_i64().map(|i| i.to_string()).unwrap_or_default()
            ));
        }
    });
}
