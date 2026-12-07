//! Deals, leads, contacts, organizations and the detail panel.

use crate::DealApp;
use craft_biz_ui::app::Frame;
use craft_biz_ui::widgets;
use egui::Ui;

pub fn deals(ui: &mut Ui, app: &mut DealApp, f: &mut Frame) {
    widgets::page_header(ui, f.t("Deals", "Deals"), "", |_| {});
    super::empty_state(ui, app, f, f.t("Deals", "Deals"));
}

pub fn leads(ui: &mut Ui, app: &mut DealApp, f: &mut Frame) {
    widgets::page_header(ui, f.t("Leads", "Leads"), "", |_| {});
    super::empty_state(ui, app, f, f.t("Leads", "Leads"));
}

pub fn contacts(ui: &mut Ui, app: &mut DealApp, f: &mut Frame) {
    widgets::page_header(ui, f.t("Kontakte", "Contacts"), "", |_| {});
    super::empty_state(ui, app, f, f.t("Kontakte", "Contacts"));
}

pub fn orgs(ui: &mut Ui, app: &mut DealApp, f: &mut Frame) {
    widgets::page_header(ui, f.t("Organisationen", "Organizations"), "", |_| {});
    super::empty_state(ui, app, f, f.t("Organisationen", "Organizations"));
}

pub fn detail(_ui: &mut Ui, _app: &mut DealApp, _f: &mut Frame) -> bool {
    false
}
