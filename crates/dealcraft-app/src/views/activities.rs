//! Activities agenda and My work.

use crate::DealApp;
use craft_biz_ui::app::Frame;
use craft_biz_ui::widgets;
use egui::Ui;

pub fn agenda(ui: &mut Ui, app: &mut DealApp, f: &mut Frame) {
    widgets::page_header(ui, f.t("Aktivit\u{e4}ten", "Activities"), "", |_| {});
    super::empty_state(ui, app, f, f.t("Aktivit\u{e4}ten", "Activities"));
}

pub fn my_work(ui: &mut Ui, app: &mut DealApp, f: &mut Frame) {
    widgets::page_header(ui, f.t("Meine Arbeit", "My work"), "", |_| {});
    super::empty_state(ui, app, f, f.t("Meine Arbeit", "My work"));
}
