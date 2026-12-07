//! Settings: team, pipelines, hand-over, GDPR, demo data, history, host.

use crate::DealApp;
use craft_biz_ui::app::Frame;
use craft_biz_ui::widgets;
use egui::Ui;

pub fn show(ui: &mut Ui, app: &mut DealApp, f: &mut Frame) {
    widgets::page_header(ui, f.t("Einstellungen", "Settings"), "", |_| {});
    super::empty_state(ui, app, f, f.t("Einstellungen", "Settings"));
}
