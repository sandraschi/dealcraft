//! Pipeline board: stages as columns, open deals as cards, drag to move.

use super::{money, short};
use crate::{Action, DealApp, Sel};
use craft_biz_ui::app::Frame;
use craft_biz_ui::kanban::{Board, Card, Column, Event};
use craft_biz_ui::widgets::{self, Kpi};
use craft_biz_ui::Tone;
use egui::Ui;
use serde_json::{json, Value};

impl DealApp {
    fn board_columns_json(&self) -> Vec<Value> {
        self.board["columns"]
            .as_array()
            .cloned()
            .unwrap_or_default()
    }

    /// (EUR total, EUR weighted, deals in other currencies) per column.
    pub fn column_sums(&self) -> Vec<(i64, i64, usize)> {
        self.board_columns_json()
            .iter()
            .map(|c| {
                (
                    c["total_cents"].as_i64().unwrap_or(0),
                    c["weighted_cents"].as_i64().unwrap_or(0),
                    c["other_currency_count"].as_u64().unwrap_or(0) as usize,
                )
            })
            .collect()
    }

    fn deal_on_board(&self, id: &str) -> Option<Value> {
        self.board_columns_json()
            .iter()
            .flat_map(|c| c["deals"].as_array().cloned().unwrap_or_default())
            .find(|d| d["id"].as_i64().map(|i| i.to_string()).as_deref() == Some(id))
    }

    pub fn board_cards(&self) -> (Vec<Column>, Vec<Card>) {
        let no_next: Vec<i64> = self.board["no_next_activity"]
            .as_array()
            .map(|a| a.iter().filter_map(Value::as_i64).collect())
            .unwrap_or_default();
        let today = self.today();
        let mut cols = Vec::new();
        let mut cards = Vec::new();
        for c in self.board_columns_json() {
            let st = &c["stage"];
            let sid = st["id"].as_i64().unwrap_or(0).to_string();
            let title = format!(
                "{} ({} %)",
                st["name"].as_str().unwrap_or(""),
                st["probability"].as_u64().unwrap_or(0)
            );
            cols.push(Column::new(sid.clone(), title, Tone::Accent));
            for d in c["deals"].as_array().cloned().unwrap_or_default() {
                let id = d["id"].as_i64().unwrap_or(0);
                let cur = d["currency"].as_str().unwrap_or("EUR");
                let mut meta = vec![money(d["value_cents"].as_i64().unwrap_or(0), cur)];
                let close = d["expected_close"].as_str().unwrap_or("");
                if !close.is_empty() {
                    meta.push(close.to_string());
                }
                let late = !close.is_empty() && !today.is_empty() && close < today.as_str();
                let mut tags = Vec::new();
                if d["commit"].as_bool() == Some(true) {
                    tags.push(("Commit".to_string(), Tone::Ok));
                }
                if d["recurring_months"].as_i64().is_some() {
                    tags.push(("Recurring".to_string(), Tone::Info));
                }
                cards.push(Card {
                    id: id.to_string(),
                    column: sid.clone(),
                    key: format!("D-{id}"),
                    title: short(d["title"].as_str().unwrap_or(""), 80),
                    tags,
                    accent: if late { Tone::Warn } else { Tone::Accent },
                    badge: no_next
                        .contains(&id)
                        .then(|| ("No next step".to_string(), Tone::Warn)),
                    assignee: d["owner"].as_str().map(str::to_string),
                    meta,
                    ..Card::default()
                });
            }
        }
        (cols, cards)
    }

    /// What a board event means. None: nothing to do.
    pub fn board_action(&self, ev: &Event) -> Option<Action> {
        match ev {
            Event::Moved { card, to, from, .. } if from != to => {
                let d = self.deal_on_board(card)?;
                Some(Action::run(
                    &format!("Move D-{card}"),
                    "deal_move",
                    json!({
                        "id": d["id"],
                        "version": d["version"],
                        "stage_id": to.parse::<i64>().ok()?,
                    }),
                ))
            }
            Event::Add { column, .. } => {
                let mut prefill = vec![("stage_id", column.clone())];
                if let Some(p) = self.pipeline_id {
                    prefill.push(("pipeline_id", p.to_string()));
                }
                Some(Action::form("deal_add", &prefill))
            }
            Event::Select(id) | Event::Open(id) => {
                id.parse().ok().map(|i| Action::Select(Sel::Deal(i)))
            }
            _ => None,
        }
    }
}

pub fn show(ui: &mut Ui, app: &mut DealApp, f: &mut Frame) {
    let pipelines: Vec<(i64, String)> = app
        .pipelines
        .iter()
        .filter_map(|p| Some((p["id"].as_i64()?, p["name"].as_str()?.to_string())))
        .collect();
    let mut picked = None;
    widgets::page_header(
        ui,
        f.t("Pipeline", "Pipeline"),
        f.t("Offene Deals nach Phase", "Open deals by stage"),
        |ui| {
            if pipelines.len() > 1 {
                let cur = app
                    .pipeline_id
                    .and_then(|id| pipelines.iter().find(|p| p.0 == id))
                    .map(|p| p.1.clone())
                    .unwrap_or_default();
                egui::ComboBox::from_id_salt("deal_pipeline_pick")
                    .selected_text(cur)
                    .show_ui(ui, |ui| {
                        for (id, name) in &pipelines {
                            if ui
                                .selectable_label(app.pipeline_id == Some(*id), name)
                                .clicked()
                            {
                                picked = Some(*id);
                            }
                        }
                    });
            }
            if widgets::primary(ui, f.t("+ Deal", "+ Deal")).clicked() {
                Action::form("deal_add", &[]).apply(f, app);
            }
        },
    );
    if let Some(p) = picked {
        app.pipeline_id = Some(p);
        let _ = <DealApp as craft_biz_ui::app::SuiteApp>::reload(app);
    }
    if super::empty_state(ui, app, f, f.t("Pipeline", "Pipeline")) {
        return;
    }
    let s = &app.status;
    widgets::kpi_row(
        ui,
        &[
            Kpi::new(
                f.t("Offene Deals", "Open deals"),
                s["open_deals"].to_string(),
            ),
            Kpi::new(
                f.t("Pipeline (EUR)", "Pipeline (EUR)"),
                money(s["eur_total_cents"].as_i64().unwrap_or(0), "EUR"),
            ),
            Kpi::new(
                f.t("Gewichtet (EUR)", "Weighted (EUR)"),
                money(s["eur_weighted_cents"].as_i64().unwrap_or(0), "EUR"),
            ),
            Kpi::new(
                f.t("Ohne n\u{e4}chsten Schritt", "No next step"),
                s["deals_without_next_activity"]
                    .as_array()
                    .map(Vec::len)
                    .unwrap_or(0)
                    .to_string(),
            )
            .note(f.t("planen", "plan one"), Tone::Warn),
        ],
    );
    let sums = app.column_sums();
    ui.horizontal_wrapped(|ui| {
        for (c, (t, w, o)) in app.board_columns_json().iter().zip(&sums) {
            let mut txt = format!(
                "{}: {} / {}",
                c["stage"]["name"].as_str().unwrap_or(""),
                money(*t, "EUR"),
                money(*w, "EUR")
            );
            if *o > 0 {
                txt.push_str(&format!(
                    " (+{o} {})",
                    f.t("andere W\u{e4}hrung", "other currency")
                ));
            }
            widgets::pill(ui, &txt, Tone::Neutral);
        }
    });
    ui.add_space(6.0);
    let (cols, cards) = app.board_cards();
    let sel = match app.sel {
        Some(Sel::Deal(id)) => Some(id.to_string()),
        _ => None,
    };
    let events = Board::new("deal_pipeline", &cols, &cards)
        .selected(sel.as_deref())
        .show(ui);
    for ev in events {
        if let Some(a) = app.board_action(&ev) {
            a.apply(f, app);
        }
    }
}
