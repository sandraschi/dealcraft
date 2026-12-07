//! Activities agenda and My work.

use super::{money, short};
use crate::{Action, DealApp, Sel};
use chrono::{Duration, NaiveDate};
use craft_biz_ui::app::Frame;
use craft_biz_ui::widgets::{self, Kpi};
use craft_biz_ui::Tone;
use egui::{RichText, Ui};
use serde_json::{json, Value};

fn date(v: &Value) -> Option<NaiveDate> {
    v.as_str()
        .and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok())
}

impl DealApp {
    /// Open activities in agenda order: ("overdue" | "today" | "week" | "later", items).
    /// "week" = the six days after today; "later" = further out or undated.
    pub fn agenda_sections(&self) -> Vec<(&'static str, Vec<Value>)> {
        let today = date(&self.status["today"]);
        let me = self.me();
        let mut out: Vec<(&'static str, Vec<Value>)> = vec![
            ("overdue", vec![]),
            ("today", vec![]),
            ("week", vec![]),
            ("later", vec![]),
        ];
        for a in &self.activities {
            if self.mine_only && a["owner"].as_str() != Some(me.as_str()) {
                continue;
            }
            let i = match (date(&a["due_date"]), today) {
                (Some(d), Some(t)) if d < t => 0,
                (Some(d), Some(t)) if d == t => 1,
                (Some(d), Some(t)) if d <= t + Duration::days(6) => 2,
                _ => 3,
            };
            out[i].1.push(a.clone());
        }
        out
    }

    pub fn done_action(&self, a: &Value) -> Action {
        Action::run(
            "Activity done",
            "deal_activity_done",
            json!({ "id": a["id"], "version": a["version"] }),
        )
    }

    /// (overdue, today, open deals, new leads) for the window's user.
    pub fn my_kpis(&self) -> (usize, usize, usize, usize) {
        let len = |k: &str| self.my[k].as_array().map(Vec::len).unwrap_or(0);
        (
            len("overdue"),
            len("today"),
            len("open_deals"),
            len("new_leads"),
        )
    }

    /// Where an activity points: the record to open.
    fn activity_target(a: &Value) -> Option<Sel> {
        if let Some(i) = a["deal_id"].as_i64() {
            return Some(Sel::Deal(i));
        }
        if let Some(i) = a["lead_id"].as_i64() {
            return Some(Sel::Lead(i));
        }
        if let Some(i) = a["contact_id"].as_i64() {
            return Some(Sel::Contact(i));
        }
        a["org_id"].as_i64().map(Sel::Org)
    }
}

fn kind_icon(k: &str) -> &'static str {
    match k {
        "call" => "\u{260e}",
        "meeting" => "\u{263a}",
        "email" => "\u{2709}",
        "note" => "\u{270e}",
        _ => "\u{2713}",
    }
}

fn activity_row(ui: &mut Ui, app: &mut DealApp, f: &mut Frame, a: &Value, tone: Tone) {
    ui.horizontal(|ui| {
        let mut done = false;
        if ui
            .checkbox(&mut done, "")
            .on_hover_text(f.t("Erledigt", "Done"))
            .changed()
            && done
        {
            app.done_action(a).apply(f, app);
        }
        ui.label(kind_icon(a["kind"].as_str().unwrap_or("")));
        let subject = a["subject"].as_str().unwrap_or("");
        let link = ui
            .link(RichText::new(short(subject, 70)).strong())
            .on_hover_text(subject);
        if link.clicked() {
            if let Some(s) = DealApp::activity_target(a) {
                Action::Select(s).apply(f, app);
            }
        }
        let when = format!(
            "{} {}",
            a["due_date"].as_str().unwrap_or(""),
            a["due_time"].as_str().unwrap_or("")
        );
        widgets::pill(ui, when.trim(), tone);
        if let Some(o) = a["owner"].as_str() {
            widgets::avatar(ui, o, 9.0).on_hover_text(o);
        }
        if ui.small_button(f.t("Bearbeiten", "Edit")).clicked() {
            Action::form(
                "deal_activity_update",
                &[
                    ("id", a["id"].to_string()),
                    ("version", a["version"].to_string()),
                ],
            )
            .apply(f, app);
        }
    });
}

pub fn agenda(ui: &mut Ui, app: &mut DealApp, f: &mut Frame) {
    widgets::page_header(
        ui,
        f.t("Aktivit\u{e4}ten", "Activities"),
        f.t(
            "Offene Anrufe, Termine und Aufgaben",
            "Open calls, meetings and tasks",
        ),
        |ui| {
            ui.checkbox(&mut app.mine_only, f.t("Nur meine", "Mine only"));
            if widgets::primary(ui, f.t("+ Aktivit\u{e4}t", "+ Activity")).clicked() {
                Action::form("deal_activity_add", &[]).apply(f, app);
            }
        },
    );
    if super::empty_state(ui, app, f, f.t("Aktivit\u{e4}ten", "Activities")) {
        return;
    }
    let titles = [
        (
            "overdue",
            f.t("\u{dc}berf\u{e4}llig", "Overdue"),
            Tone::Danger,
        ),
        ("today", f.t("Heute", "Today"), Tone::Warn),
        (
            "week",
            f.t("N\u{e4}chste 7 Tage", "Next 7 days"),
            Tone::Info,
        ),
        (
            "later",
            f.t("Sp\u{e4}ter / ohne Datum", "Later / no date"),
            Tone::Neutral,
        ),
    ];
    let secs = app.agenda_sections();
    egui::ScrollArea::vertical()
        .id_salt("deal_agenda")
        .show(ui, |ui| {
            for (key, items) in secs {
                let Some((_, title, tone)) = titles.iter().find(|t| t.0 == key) else {
                    continue;
                };
                widgets::section(ui, title, Some(items.len()));
                if items.is_empty() {
                    ui.label(RichText::new(f.t("Nichts.", "Nothing.")).weak());
                }
                for a in &items {
                    activity_row(ui, app, f, a, *tone);
                }
                ui.add_space(8.0);
            }
        });
}

pub fn my_work(ui: &mut Ui, app: &mut DealApp, f: &mut Frame) {
    let me = app.me();
    widgets::page_header(ui, f.t("Meine Arbeit", "My work"), &me, |_| {});
    if super::empty_state(ui, app, f, f.t("Meine Arbeit", "My work")) {
        return;
    }
    let (od, td, deals, leads) = app.my_kpis();
    let mut overdue = Kpi::new(f.t("\u{dc}berf\u{e4}llig", "Overdue"), od.to_string());
    if od > 0 {
        overdue = overdue.note(f.t("aufholen", "catch up"), Tone::Danger);
    }
    widgets::kpi_row(
        ui,
        &[
            overdue,
            Kpi::new(f.t("Heute", "Today"), td.to_string()),
            Kpi::new(f.t("Offene Deals", "Open deals"), deals.to_string()),
            Kpi::new(f.t("Neue Leads", "New leads"), leads.to_string()),
        ],
    );
    let my = app.my.clone();
    egui::ScrollArea::vertical()
        .id_salt("deal_my")
        .show(ui, |ui| {
            for (key, title, tone) in [
                (
                    "overdue",
                    f.t("\u{dc}berf\u{e4}llig", "Overdue"),
                    Tone::Danger,
                ),
                ("today", f.t("Heute", "Today"), Tone::Warn),
                (
                    "next_7_days",
                    f.t("N\u{e4}chste 7 Tage", "Next 7 days"),
                    Tone::Info,
                ),
            ] {
                let items = my[key].as_array().cloned().unwrap_or_default();
                widgets::section(ui, title, Some(items.len()));
                for a in &items {
                    activity_row(ui, app, f, a, tone);
                }
            }
            let deals = my["open_deals"].as_array().cloned().unwrap_or_default();
            widgets::section(
                ui,
                f.t("Meine offenen Deals", "My open deals"),
                Some(deals.len()),
            );
            for d in &deals {
                ui.horizontal(|ui| {
                    let t = d["title"].as_str().unwrap_or("");
                    if ui.link(short(t, 70)).on_hover_text(t).clicked() {
                        if let Some(i) = d["id"].as_i64() {
                            Action::Select(Sel::Deal(i)).apply(f, app);
                        }
                    }
                    ui.label(money(
                        d["value_cents"].as_i64().unwrap_or(0),
                        d["currency"].as_str().unwrap_or("EUR"),
                    ));
                });
            }
            let leads = my["new_leads"].as_array().cloned().unwrap_or_default();
            widgets::section(
                ui,
                f.t("Meine neuen Leads", "My new leads"),
                Some(leads.len()),
            );
            for l in &leads {
                let t = l["title"].as_str().unwrap_or("");
                if ui.link(short(t, 70)).on_hover_text(t).clicked() {
                    if let Some(i) = l["id"].as_i64() {
                        Action::Select(Sel::Lead(i)).apply(f, app);
                    }
                }
            }
        });
}
