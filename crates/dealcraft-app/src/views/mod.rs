//! The window's pages. Each page reads the app's view models and turns
//! clicks into [`crate::Action`]s.

pub mod activities;
pub mod lists;
pub mod pipeline;
pub mod quotes;
pub mod settings;

use crate::{Action, DealApp, READ_ONLY_MSG};
use craft_biz_ui::app::Frame;
use craft_biz_ui::{widgets, Tone};
use egui::Ui;
use serde_json::json;

pub fn offline_banner(ui: &mut Ui, app: &DealApp, f: &Frame) {
    widgets::card(ui, |ui| {
        ui.horizontal(|ui| {
            widgets::pill(ui, f.t("Offline", "Offline"), Tone::Danger);
            ui.label(f.t(
                "Team-Host nicht erreichbar, nur Lesen. Neuer Versuch alle paar Sekunden.",
                READ_ONLY_MSG,
            ));
            if let Some(e) = &app.offline {
                ui.label(egui::RichText::new(e).small());
            }
        });
    });
    ui.add_space(6.0);
}

/// Empty database: offer the demo data (the only way to get it from the window).
pub fn empty_state(ui: &mut Ui, app: &mut DealApp, f: &mut Frame, title: &str) -> bool {
    if !app.is_empty_db() {
        return false;
    }
    widgets::empty_state(
        ui,
        title,
        f.t(
            "Noch keine Daten. Leads und Deals anlegen oder Demo-Daten laden.",
            "No data yet. Add leads and deals, or load the demo data.",
        ),
    );
    ui.vertical_centered(|ui| {
        if widgets::primary(ui, f.t("Demo-Daten laden", "Load demo data")).clicked() {
            Action::run(f.t("Demo-Daten", "Demo data"), "deal_demo_seed", json!({})).apply(f, app);
        }
    });
    true
}

/// "1.250,00 EUR" from cents.
pub fn money(cents: i64, currency: &str) -> String {
    format!(
        "{} {currency}",
        craft_biz::Money::from_cents(cents).format_de()
    )
}

/// Shorten for one-line layouts; the full text goes in the tooltip.
pub fn short(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let cut: String = s.chars().take(max.saturating_sub(1)).collect();
        format!("{cut}\u{2026}")
    }
}
