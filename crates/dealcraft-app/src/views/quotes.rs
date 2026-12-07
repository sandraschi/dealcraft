//! Quotes: table, detail body (lines, totals per VAT rate) and the
//! buttons for each state of a quote.

use super::lists::{table_page, Rows};
use super::{money, short};
use crate::{default_out_dir, Action, DealApp, Sel};
use craft_biz_ui::app::Frame;
use craft_biz_ui::table::{Cell, Col};
use craft_biz_ui::widgets;
use craft_biz_ui::Tone;
use egui::{RichText, Ui};
use serde_json::{json, Value};

fn s(v: &Value) -> String {
    v.as_str().map(str::to_string).unwrap_or_default()
}

pub fn status_tone(st: &str) -> Tone {
    match st {
        "accepted" => Tone::Ok,
        "rejected" | "expired" => Tone::Danger,
        "sent" => Tone::Info,
        "superseded" => Tone::Neutral,
        _ => Tone::Accent,
    }
}

fn label(q: &Value) -> String {
    format!(
        "{} rev {}",
        s(&q["number"]),
        q["revision"].as_i64().unwrap_or(1)
    )
}

impl DealApp {
    fn deal_title(&self, id: &Value) -> String {
        id.as_i64()
            .and_then(|i| self.deals.iter().find(|d| d["id"].as_i64() == Some(i)))
            .map(|d| s(&d["title"]))
            .unwrap_or_default()
    }

    pub fn quote_table(&self) -> (Vec<Col>, Rows) {
        let cols = vec![
            Col::new("Quote", 1.8).min(150.0),
            Col::new("Deal", 3.0),
            Col::new("Valid until", 1.1).prio(1),
            Col::num("Gross", 1.6).min(120.0),
            Col::new("Status", 1.0),
        ];
        let rows = self
            .quotes
            .iter()
            .map(|q| {
                let st = s(&q["status"]);
                (
                    q["id"].as_i64().map(|i| i.to_string()).unwrap_or_default(),
                    vec![
                        Cell::Mono(label(q)),
                        Cell::Strong(short(&self.deal_title(&q["deal_id"]), 60)),
                        Cell::Weak(s(&q["valid_until"])),
                        Cell::Money(money(
                            q["totals"]["gross_cents"].as_i64().unwrap_or(0),
                            q["currency"].as_str().unwrap_or("EUR"),
                        )),
                        Cell::Pill(st.clone(), status_tone(&st)),
                    ],
                )
            })
            .collect();
        (cols, rows)
    }

    /// Buttons for one quote (the `deal_quote_show` JSON).
    pub fn quote_actions(&self, q: &Value) -> Vec<(String, Action)> {
        let id = q["id"].clone();
        let ver = q["version"].clone();
        let iv = [("id", id.to_string()), ("version", ver.to_string())];
        let out_dir = default_out_dir();
        let mut v: Vec<(String, Action)> = Vec::new();
        match q["status"].as_str().unwrap_or("") {
            "draft" => {
                v.push(("Add line".into(), Action::form("deal_quote_line_add", &iv)));
                v.push(("Edit".into(), Action::form("deal_quote_update", &iv)));
                v.push((
                    "Send".into(),
                    Action::run(
                        "Quote sent",
                        "deal_quote_send",
                        json!({ "id": id, "version": ver }),
                    ),
                ));
                for l in q["lines"].as_array().cloned().unwrap_or_default() {
                    v.push((
                        format!("Remove line {}", short(&s(&l["description"]), 24)),
                        Action::run(
                            "Line removed",
                            "deal_quote_line_remove",
                            json!({ "id": id, "version": ver, "line_id": l["id"] }),
                        ),
                    ));
                }
            }
            "sent" => {
                v.push((
                    "Accept".into(),
                    Action::Confirm {
                        question: format!(
                            "Mark {} accepted? With the craft bus on, billcraft gets an invoice draft.",
                            label(q)
                        ),
                        label: "Quote accepted".into(),
                        tool: "deal_quote_accept".into(),
                        args: json!({ "id": id, "version": ver }),
                    },
                ));
                v.push((
                    "Reject".into(),
                    Action::run(
                        "Quote rejected",
                        "deal_quote_reject",
                        json!({ "id": id, "version": ver }),
                    ),
                ));
                v.push((
                    "Revise".into(),
                    Action::run("New revision", "deal_quote_revise", json!({ "id": id })),
                ));
            }
            "rejected" | "expired" => v.push((
                "Revise".into(),
                Action::run("New revision", "deal_quote_revise", json!({ "id": id })),
            )),
            _ => {}
        }
        v.push((
            "PDF".into(),
            Action::form(
                "deal_quote_render",
                &[("id", id.to_string()), ("out_dir", out_dir.clone())],
            ),
        ));
        v.push((
            "E-mail draft".into(),
            Action::form(
                "deal_quote_mail_draft",
                &[("id", id.to_string()), ("out_dir", out_dir)],
            ),
        ));
        if let Some(d) = q["deal_id"].as_i64() {
            v.push(("Open deal".into(), Action::Select(Sel::Deal(d))));
        }
        v
    }
}

pub fn page(ui: &mut Ui, app: &mut DealApp, f: &mut Frame) {
    let data = app.quote_table();
    table_page(
        ui,
        app,
        f,
        f.t("Angebote", "Quotes"),
        "deal_quote_create",
        "deal_quotes",
        data,
        Sel::Quote,
    );
}

/// Body of the detail panel for a quote.
pub fn detail_body(ui: &mut Ui, f: &Frame, q: &Value) {
    ui.heading(label(q));
    ui.label(RichText::new(s(&q["deal_title"])).strong());
    let st = s(&q["status"]);
    widgets::pill(ui, &st, status_tone(&st));
    let cur = q["currency"].as_str().unwrap_or("EUR");
    for (k, v) in [
        (f.t("Kunde", "Customer"), s(&q["customer"])),
        (f.t("G\u{fc}ltig bis", "Valid until"), s(&q["valid_until"])),
        (f.t("Gesendet", "Sent"), s(&q["sent_on"])),
        (f.t("Entschieden", "Decided"), s(&q["decided_on"])),
    ] {
        if !v.is_empty() {
            widgets::field(ui, k, |ui| {
                ui.label(&v);
            });
        }
    }
    let lines = q["lines"].as_array().cloned().unwrap_or_default();
    widgets::section(ui, f.t("Positionen", "Lines"), Some(lines.len()));
    for l in &lines {
        ui.label(format!(
            "{}  x {}  @ {}  {} %  = {}",
            short(&s(&l["description"]), 40),
            dealcraft_core::quote_doc::qty(l["qty_milli"].as_i64().unwrap_or(0)),
            money(l["unit_cents"].as_i64().unwrap_or(0), cur),
            l["vat_pct"].as_i64().unwrap_or(0),
            money(l["net_cents"].as_i64().unwrap_or(0), cur),
        ))
        .on_hover_text(s(&l["description"]));
    }
    let t = &q["totals"];
    widgets::section(ui, f.t("Summen", "Totals"), None);
    let c = |k: &str| t[k].as_i64().unwrap_or(0);
    ui.label(format!(
        "{}: {}",
        f.t("Netto", "Net"),
        money(c("net_cents"), cur)
    ));
    if c("discount_cents") > 0 {
        ui.label(format!(
            "{} ({} bp): -{}",
            f.t("Rabatt", "Discount"),
            q["discount_bp"],
            money(c("discount_cents"), cur)
        ));
    }
    for r in t["by_rate"].as_array().cloned().unwrap_or_default() {
        ui.label(format!(
            "{} {} %: {}",
            f.t("USt", "VAT"),
            r[0],
            money(r[2].as_i64().unwrap_or(0), cur)
        ));
    }
    ui.label(
        RichText::new(format!(
            "{}: {}",
            f.t("Brutto", "Gross"),
            money(c("gross_cents"), cur)
        ))
        .strong(),
    );
}
