//! DealCraft window: a sales CRM in the layout of Pipedrive / Zoho CRM
//! (pipeline board, deals, leads, contacts, organizations, activities, my
//! work, settings) on the suite frame.
//!
//! Every read and write goes through a `craft_host::client::CommandSink`:
//! the local database by default, a team host when `DEALCRAFT_SERVER` is set.
//! Views are built from read-only tool results, so both modes share one path.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod views;

use craft_biz::bus::Bus;
use craft_biz_ui::app::{self, AppMenus, Frame, NavEntry, SuiteApp, Wiring};
use craft_biz_ui::help::{AppInfo, Doc};
use craft_biz_ui::menu::{Item, Menu};
use craft_biz_ui::Tone;
use craft_host::client::{CommandSink, LocalSink, RemoteSink, SinkError};
use dealcraft_core::{handle, is_read_only, tools, Ctx, DealHost, APP, VERSION};
use egui::Ui;
use serde_json::{json, Value};
use std::path::Path;
use std::time::{Duration, Instant};

pub const V_PIPELINE: usize = 0;
pub const V_MY: usize = 1;
pub const V_DEALS: usize = 2;
pub const V_LEADS: usize = 3;
pub const V_CONTACTS: usize = 4;
pub const V_ORGS: usize = 5;
pub const V_ACTIVITIES: usize = 6;
pub const V_QUOTES: usize = 7;
pub const V_SETTINGS: usize = 8;
pub const VIEWS: usize = 9;

/// How often the window asks for teammates' changes.
const TICK: Duration = Duration::from_secs(3);

pub const READ_ONLY_MSG: &str = "Team host not reachable, read only";

/// Every MCP tool and where the window performs it (checked by a test).
pub const COVERAGE: &[(&str, &str)] = &[
    ("deal_status", "Pipeline header KPIs; nav badges"),
    ("deal_my_work", "My work page"),
    ("deal_owner_list", "Settings > Team; owner pickers"),
    ("deal_owner_upsert", "Settings > Team > Add salesperson"),
    (
        "deal_owner_active",
        "Settings > Team > Activate / Deactivate",
    ),
    ("deal_org_list", "Organizations table"),
    ("deal_org_show", "Organization detail panel"),
    (
        "deal_org_add",
        "Insert > New organization; Organizations > New",
    ),
    ("deal_org_update", "Organization detail > Edit"),
    ("deal_contact_list", "Contacts table"),
    ("deal_contact_show", "Contact detail panel"),
    ("deal_contact_add", "Insert > New contact; Contacts > New"),
    ("deal_contact_update", "Contact detail > Edit"),
    ("deal_lead_list", "Leads table"),
    ("deal_lead_show", "Lead detail panel"),
    ("deal_lead_add", "Insert > New lead; Leads > New"),
    ("deal_lead_update", "Lead detail > Edit, Qualify"),
    ("deal_lead_disqualify", "Lead detail > Disqualify"),
    ("deal_lead_convert", "Lead detail > Convert to deal"),
    (
        "deal_pipeline_list",
        "Pipeline picker; Settings > Pipelines",
    ),
    ("deal_pipeline_add", "Settings > Pipelines > New pipeline"),
    ("deal_stage_add", "Settings > Pipelines > Add stage"),
    ("deal_stage_update", "Settings > Pipelines > Edit stage"),
    ("deal_stage_delete", "Settings > Pipelines > Delete stage"),
    ("deal_list", "Deals table"),
    ("deal_show", "Deal detail panel"),
    ("deal_board", "Pipeline board"),
    (
        "deal_add",
        "Pipeline column + ; Insert > New deal; Deals > New",
    ),
    ("deal_update", "Deal detail > Edit, Commit"),
    (
        "deal_move",
        "Pipeline board drag and drop; Deal detail > Move",
    ),
    ("deal_win", "Deal detail > Won"),
    ("deal_lose", "Deal detail > Lost"),
    ("deal_reopen", "Deal detail > Reopen"),
    ("deal_activity_list", "Activities agenda; detail panels"),
    (
        "deal_activity_add",
        "Insert > New activity; detail panels > + Activity",
    ),
    ("deal_activity_update", "Activities agenda > Edit"),
    (
        "deal_activity_done",
        "Activities agenda and detail panels: done box",
    ),
    (
        "deal_reassign",
        "Settings > Team > Hand over; Commands > Hand over",
    ),
    (
        "deal_gdpr_export",
        "Contact / lead detail > GDPR export; Commands > GDPR export",
    ),
    (
        "deal_gdpr_erase",
        "Contact / lead detail > GDPR erase; Commands > GDPR erase",
    ),
    ("deal_history", "Settings > History"),
    (
        "deal_demo_seed",
        "Empty states > Load demo data; Commands > Load demo data",
    ),
    ("deal_quote_list", "Quotes table; deal detail > Quotes"),
    ("deal_quote_show", "Quote detail panel"),
    ("deal_quote_create", "Deal detail > + Quote; Quotes > New"),
    ("deal_quote_line_add", "Quote detail > Add line"),
    ("deal_quote_line_remove", "Quote detail > Remove line"),
    ("deal_quote_update", "Quote detail > Edit"),
    ("deal_quote_send", "Quote detail > Send"),
    ("deal_quote_accept", "Quote detail > Accept"),
    ("deal_quote_reject", "Quote detail > Reject"),
    ("deal_quote_revise", "Quote detail > Revise"),
    ("deal_quote_render", "Quote detail > PDF"),
    ("deal_quote_mail_draft", "Quote detail > E-mail draft"),
    (
        "deal_company_show",
        "Settings > Company; quote PDFs and drafts",
    ),
    (
        "deal_company_set",
        "Settings > Company details; Commands > Company details",
    ),
    (
        "deal_mail_ingest",
        "Settings > Log e-mails; Commands > Log e-mails",
    ),
    ("deal_mail_list", "Deal detail > E-mails"),
    ("deal_mail_draft", "Contact detail > E-mail draft"),
    ("deal_contract_request", "Deal detail > Request contract"),
    (
        "deal_inbox_drain",
        "Settings > Check inbox; Commands > Check inbox; bus panel",
    ),
    ("deal_outbox_list", "Settings > Craft bus (sent hand-overs)"),
    (
        "deal_pipeline_send_tasks",
        "Settings > Pipelines > Send tasks to taskcraft",
    ),
];

/// Where PDFs and drafts go unless the user picks another folder:
/// Documents\DealCraft in the user's home (worked out at run time).
pub fn default_out_dir() -> String {
    std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .map(|h| Path::new(&h).join("Documents").join("DealCraft"))
        .unwrap_or_else(|_| std::env::temp_dir().join("DealCraft"))
        .display()
        .to_string()
}

/// What a click in a view should do. Views forward it to the frame; tests
/// check it without drawing.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Run {
        label: String,
        tool: String,
        args: Value,
    },
    Confirm {
        question: String,
        label: String,
        tool: String,
        args: Value,
    },
    Form {
        tool: String,
        prefill: Vec<(String, String)>,
    },
    Select(Sel),
}

impl Action {
    pub fn run(label: &str, tool: &str, args: Value) -> Action {
        Action::Run {
            label: label.into(),
            tool: tool.into(),
            args,
        }
    }
    pub fn form(tool: &str, prefill: &[(&str, String)]) -> Action {
        Action::Form {
            tool: tool.into(),
            prefill: prefill
                .iter()
                .map(|(k, v)| (k.to_string(), v.clone()))
                .collect(),
        }
    }
    pub fn apply(self, f: &mut Frame, app: &mut DealApp) {
        match self {
            Action::Run { label, tool, args } => f.run(label, &tool, args),
            Action::Confirm {
                question,
                label,
                tool,
                args,
            } => f.run_confirm(question, label, &tool, args),
            Action::Form { tool, prefill } => {
                let p: Vec<(&str, &str)> = prefill
                    .iter()
                    .map(|(k, v)| (k.as_str(), v.as_str()))
                    .collect();
                f.form(&tool, &p);
            }
            Action::Select(s) => app.select_record(s),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sel {
    Deal(i64),
    Lead(i64),
    Contact(i64),
    Org(i64),
    Quote(i64),
}

pub struct DealApp {
    sink: Box<dyn CommandSink>,
    remote: Option<String>,
    db_label: String,
    lang_de: bool,
    bus: Bus,
    /// Set while the team host cannot be reached.
    pub offline: Option<String>,
    last_event: i64,
    last_tick: Option<Instant>,
    // view models (tool JSON)
    pub status: Value,
    pub my: Value,
    pub pipelines: Vec<Value>,
    pub pipeline_id: Option<i64>,
    pub board: Value,
    pub deals: Vec<Value>,
    pub leads: Vec<Value>,
    pub contacts: Vec<Value>,
    pub orgs: Vec<Value>,
    pub activities: Vec<Value>,
    pub owners: Vec<Value>,
    pub history: Vec<Value>,
    pub quotes: Vec<Value>,
    pub company: Value,
    pub outbox: Vec<Value>,
    pub sel: Option<Sel>,
    pub detail: Value,
    pub mine_only: bool,
}

fn arr(v: Value) -> Vec<Value> {
    match v {
        Value::Array(a) => a,
        _ => Vec::new(),
    }
}

fn sink_text(e: SinkError) -> String {
    match e {
        SinkError::Conflict(c) => {
            format!("Changed by {} since you read it; reloaded.", c.changed_by)
        }
        SinkError::Offline(_) => READ_ONLY_MSG.to_string(),
        other => other.to_string(),
    }
}

impl DealApp {
    fn with_sink(sink: Box<dyn CommandSink>, remote: Option<String>, db_label: String) -> DealApp {
        DealApp {
            sink,
            remote,
            db_label,
            lang_de: false,
            bus: Bus::new(Bus::default_root()),
            offline: None,
            last_event: 0,
            last_tick: None,
            status: Value::Null,
            my: Value::Null,
            pipelines: Vec::new(),
            pipeline_id: None,
            board: Value::Null,
            deals: Vec::new(),
            leads: Vec::new(),
            contacts: Vec::new(),
            orgs: Vec::new(),
            activities: Vec::new(),
            owners: Vec::new(),
            history: Vec::new(),
            quotes: Vec::new(),
            company: Value::Null,
            outbox: Vec::new(),
            sel: None,
            detail: Value::Null,
            mine_only: false,
        }
    }

    /// The local database, as the window's user.
    pub fn local(ctx: Ctx, db_label: String) -> DealApp {
        let actor = ctx.actor.clone();
        let sink = LocalSink {
            app: DealHost {
                ctx,
                serving: false,
            },
            actor,
        };
        DealApp::with_sink(Box::new(sink), None, db_label)
    }

    /// A team host.
    pub fn remote(url: &str, token: &str) -> Result<DealApp, String> {
        let sink = RemoteSink::new(url, token).map_err(|e| e.to_string())?;
        Ok(DealApp::with_sink(
            Box::new(sink),
            Some(url.to_string()),
            url.to_string(),
        ))
    }

    pub fn is_remote(&self) -> bool {
        self.remote.is_some()
    }

    /// A read-only tool call. Marks the window offline when the host is gone.
    pub fn read(&mut self, tool: &str, args: Value) -> Result<Value, String> {
        match self.sink.call(tool, &args) {
            Ok(v) => {
                self.offline = None;
                Ok(v)
            }
            Err(SinkError::Offline(e)) => {
                self.offline = Some(e);
                Err(READ_ONLY_MSG.into())
            }
            Err(e) => Err(sink_text(e)),
        }
    }

    pub fn t<'a>(&self, de: &'a str, en: &'a str) -> &'a str {
        if self.lang_de {
            de
        } else {
            en
        }
    }

    /// Handle of the user this window works as.
    pub fn me(&self) -> String {
        self.my["owner"]
            .as_str()
            .map(str::to_string)
            .unwrap_or_else(|| "me".into())
    }

    pub fn today(&self) -> String {
        self.status["today"].as_str().unwrap_or("").to_string()
    }

    pub fn select_record(&mut self, s: Sel) {
        self.sel = Some(s);
        self.load_detail();
    }

    fn load_detail(&mut self) {
        let Some(s) = self.sel else {
            self.detail = Value::Null;
            return;
        };
        let (tool, id) = match s {
            Sel::Deal(id) => ("deal_show", id),
            Sel::Lead(id) => ("deal_lead_show", id),
            Sel::Contact(id) => ("deal_contact_show", id),
            Sel::Org(id) => ("deal_org_show", id),
            Sel::Quote(id) => ("deal_quote_show", id),
        };
        match self.read(tool, json!({ "id": id })) {
            Ok(v) => self.detail = v,
            Err(_) => {
                self.sel = None;
                self.detail = Value::Null;
            }
        }
    }

    /// Ask for teammates' changes at most every few seconds; reload on news.
    pub fn tick(&mut self) {
        let due = self.last_tick.is_none_or(|t| t.elapsed() >= TICK);
        if !due {
            return;
        }
        self.last_tick = Some(Instant::now());
        match self.sink.events_since(self.last_event, 0) {
            Ok((evs, last)) => {
                let was_offline = self.offline.take().is_some();
                if !evs.is_empty() || was_offline {
                    self.last_event = last;
                    let _ = self.reload();
                }
            }
            Err(SinkError::Offline(e)) => self.offline = Some(e),
            Err(_) => {}
        }
    }

    fn catch_up_events(&mut self) {
        loop {
            match self.sink.events_since(self.last_event, 0) {
                Ok((evs, last)) if !evs.is_empty() && last > self.last_event => {
                    self.last_event = last
                }
                _ => break,
            }
        }
    }

    pub fn is_empty_db(&self) -> bool {
        self.deals.is_empty()
            && self.leads.is_empty()
            && self.contacts.is_empty()
            && self.orgs.is_empty()
    }
}

impl SuiteApp for DealApp {
    fn name(&self) -> &'static str {
        "DealCraft"
    }
    fn id(&self) -> &'static str {
        APP
    }
    fn tone(&self) -> Tone {
        Tone::Ok
    }
    fn version(&self) -> &'static str {
        VERSION
    }
    fn tools(&self) -> Vec<Value> {
        tools()
    }

    fn call(&mut self, tool: &str, args: &Value) -> Result<Value, String> {
        if self.offline.is_some() && !is_read_only(tool) {
            return Err(READ_ONLY_MSG.into());
        }
        match self.sink.call(tool, args) {
            Ok(v) => Ok(v),
            Err(SinkError::Offline(e)) => {
                self.offline = Some(e);
                Err(READ_ONLY_MSG.into())
            }
            Err(e) => Err(sink_text(e)),
        }
    }

    fn reload(&mut self) -> Result<(), String> {
        self.status = self.read("deal_status", json!({}))?;
        self.my = self.read("deal_my_work", json!({}))?;
        self.pipelines = arr(self.read("deal_pipeline_list", json!({}))?);
        let pid = self
            .pipeline_id
            .filter(|p| self.pipelines.iter().any(|x| x["id"].as_i64() == Some(*p)))
            .or_else(|| self.pipelines.first().and_then(|p| p["id"].as_i64()));
        self.pipeline_id = pid;
        self.board = match pid {
            Some(p) => self.read("deal_board", json!({ "pipeline_id": p }))?,
            None => Value::Null,
        };
        self.deals = arr(self.read("deal_list", json!({}))?);
        self.leads = arr(self.read("deal_lead_list", json!({}))?);
        self.contacts = arr(self.read("deal_contact_list", json!({}))?);
        self.orgs = arr(self.read("deal_org_list", json!({}))?);
        self.activities = arr(self.read("deal_activity_list", json!({ "include_done": false }))?);
        self.owners = arr(self.read("deal_owner_list", json!({}))?);
        self.quotes = arr(self.read("deal_quote_list", json!({}))?);
        self.company = self.read("deal_company_show", json!({}))?;
        self.outbox = arr(self.read("deal_outbox_list", json!({ "limit": 50 }))?);
        self.catch_up_events();
        let since = (self.last_event - 100).max(0);
        self.history = arr(self.read("deal_history", json!({ "since": since, "limit": 100 }))?);
        self.history.reverse();
        self.load_detail();
        Ok(())
    }

    fn nav(&self, f: &Frame) -> Vec<NavEntry> {
        let overdue = self.status["overdue_activities"].as_u64().unwrap_or(0) as usize;
        let new_leads = self.status["new_leads"].as_u64().unwrap_or(0) as usize;
        let mut v = vec![
            NavEntry::new("\u{25a6}", f.t("Pipeline", "Pipeline"))
                .group(f.t("Verkauf", "Sales"))
                .view(V_PIPELINE),
            NavEntry::new("\u{2605}", f.t("Meine Arbeit", "My work")).view(V_MY),
            NavEntry::new("\u{2630}", f.t("Deals", "Deals")).view(V_DEALS),
            NavEntry::new("\u{2709}", f.t("Leads", "Leads")).view(V_LEADS),
            NavEntry::new("\u{2696}", f.t("Angebote", "Quotes")).view(V_QUOTES),
            NavEntry::new("\u{263a}", f.t("Kontakte", "Contacts"))
                .group(f.t("Kontakte", "People"))
                .view(V_CONTACTS),
            NavEntry::new("\u{2302}", f.t("Organisationen", "Organizations")).view(V_ORGS),
            NavEntry::new("\u{2713}", f.t("Aktivit\u{e4}ten", "Activities"))
                .group(f.t("Planung", "Planning"))
                .view(V_ACTIVITIES),
            NavEntry::new("\u{2699}", f.t("Einstellungen", "Settings")).view(V_SETTINGS),
        ];
        if new_leads > 0 {
            v[3] = NavEntry::new("\u{2709}", f.t("Leads", "Leads"))
                .view(V_LEADS)
                .badge(new_leads, Tone::Info);
        }
        if overdue > 0 {
            v[7] = NavEntry::new("\u{2713}", f.t("Aktivit\u{e4}ten", "Activities"))
                .group(f.t("Planung", "Planning"))
                .view(V_ACTIVITIES)
                .badge(overdue, Tone::Warn);
        }
        v
    }

    fn view(&mut self, ui: &mut Ui, view: usize, f: &mut Frame) {
        self.lang_de = f.lang_de;
        self.tick();
        ui.ctx().request_repaint_after(TICK);
        if self.offline.is_some() {
            views::offline_banner(ui, self, f);
        }
        match view {
            V_PIPELINE => views::pipeline::show(ui, self, f),
            V_MY => views::activities::my_work(ui, self, f),
            V_DEALS => views::lists::deals(ui, self, f),
            V_LEADS => views::lists::leads(ui, self, f),
            V_CONTACTS => views::lists::contacts(ui, self, f),
            V_ORGS => views::lists::orgs(ui, self, f),
            V_ACTIVITIES => views::activities::agenda(ui, self, f),
            V_QUOTES => views::quotes::page(ui, self, f),
            _ => views::settings::show(ui, self, f),
        }
    }

    fn detail(&mut self, ui: &mut Ui, _view: usize, f: &mut Frame) -> bool {
        views::lists::detail(ui, self, f)
    }

    fn has_detail(&self, _view: usize) -> bool {
        self.sel.is_some() && !self.detail.is_null()
    }

    fn bus(&self) -> &Bus {
        &self.bus
    }

    fn wiring(&self) -> Wiring {
        (
            vec![
                ("form.submitted", "formcraft web form becomes a lead"),
                ("renewal.due", "gaincraft renewal becomes a deal"),
                ("expansion.requested", "gaincraft expansion becomes a deal"),
            ],
            vec![
                ("deal.won", "won deal to gaincraft (customer account)"),
                (
                    "quote.accepted",
                    "accepted quote to billcraft (invoice draft)",
                ),
                (
                    "contract.requested",
                    "contract draft request to contractcraft",
                ),
                ("task.requested", "deal task to taskcraft (per pipeline)"),
            ],
        )
    }

    fn drain_tool(&self) -> Option<&'static str> {
        Some("deal_inbox_drain")
    }

    fn status_info(&self) -> String {
        match (&self.remote, &self.offline) {
            (Some(u), Some(_)) => format!("Team host {u} (not reachable, read only)"),
            (Some(u), None) => format!("Team host {u} as {}", self.me()),
            (None, _) => self.db_label.clone(),
        }
    }

    fn select(&mut self, key: &str) {
        if let Some(id) = key.strip_prefix("D-").and_then(|s| s.parse().ok()) {
            self.select_record(Sel::Deal(id));
        } else if key.starts_with("Q-") {
            // A quote number opens its newest revision.
            let id = self
                .quotes
                .iter()
                .filter(|q| q["number"] == key)
                .filter_map(|q| q["id"].as_i64())
                .max();
            if let Some(id) = id {
                self.select_record(Sel::Quote(id));
            }
        }
    }

    fn smoke_tool(&self) -> &'static str {
        "deal_status"
    }

    fn set_lang(&mut self, de: bool) {
        self.lang_de = de;
    }

    fn menus(&self, f: &Frame) -> AppMenus {
        let insert = Menu::new(
            f.t("Einf\u{fc}gen", "Insert"),
            vec![
                Item::form(f.t("Neuer Deal", "New deal"), "deal_add", &[]),
                Item::form(f.t("Neuer Lead", "New lead"), "deal_lead_add", &[]),
                Item::form(f.t("Neuer Kontakt", "New contact"), "deal_contact_add", &[]),
                Item::form(
                    f.t("Neue Organisation", "New organization"),
                    "deal_org_add",
                    &[],
                ),
                Item::form(
                    f.t("Neue Aktivit\u{e4}t", "New activity"),
                    "deal_activity_add",
                    &[],
                ),
            ],
        );
        let commands = Menu::new(
            f.t("Befehle", "Commands"),
            vec![
                Item::form(
                    f.t("Arbeit \u{fc}bergeben", "Hand over work"),
                    "deal_reassign",
                    &[],
                ),
                Item::run(
                    f.t("Demo-Daten laden", "Load demo data"),
                    "deal_demo_seed",
                    json!({}),
                )
                .enabled(self.is_empty_db()),
                Item::sep(),
                Item::run(
                    f.t("Posteingang pr\u{fc}fen", "Check inbox"),
                    "deal_inbox_drain",
                    json!({}),
                ),
                Item::form(
                    f.t("E-Mails protokollieren", "Log e-mails"),
                    "deal_mail_ingest",
                    &[],
                ),
                Item::form(
                    f.t("Firmendaten", "Company details"),
                    "deal_company_set",
                    &[],
                ),
                Item::sep(),
                Item::form(
                    f.t("DSGVO-Auskunft", "GDPR export"),
                    "deal_gdpr_export",
                    &[],
                ),
                Item::form(
                    f.t("DSGVO-L\u{f6}schung", "GDPR erase"),
                    "deal_gdpr_erase",
                    &[],
                ),
            ],
        );
        AppMenus {
            middle: vec![insert, commands],
            ..AppMenus::default()
        }
    }

    fn info(&self) -> AppInfo {
        AppInfo {
            name: self.name().into(),
            version: self.version().into(),
            license: "MIT OR Apache-2.0".into(),
            ..AppInfo::default()
        }
    }

    fn docs(&self) -> Vec<Doc> {
        Vec::new()
    }

    fn help_md(&self) -> Option<&'static str> {
        Some(include_str!("../../../HELP.md"))
    }
}

/// Open the window's data: a team host when `DEALCRAFT_SERVER` is set,
/// otherwise the database file.
pub fn open(db: &Path) -> Result<DealApp, String> {
    let mut app = match std::env::var("DEALCRAFT_SERVER")
        .ok()
        .filter(|s| !s.trim().is_empty())
    {
        Some(url) => {
            let token = dealcraft_core::team_token(&url)?;
            DealApp::remote(&url, &token)?
        }
        None => {
            let crm = dealcraft_store::Crm::open(db).map_err(|e| e.to_string())?;
            let user = std::env::var("USERNAME")
                .or_else(|_| std::env::var("USER"))
                .unwrap_or_else(|_| "desktop".into());
            let actor = format!("user:{}", handle(&user));
            DealApp::local(
                Ctx {
                    crm,
                    actor,
                    today: None,
                    bus: dealcraft_core::default_bus(),
                },
                db.display().to_string(),
            )
        }
    };
    let _ = app.reload();
    Ok(app)
}

/// The window inside another app (SMBCraft).
pub fn open_embedded(db: &Path) -> Result<app::Shell<DealApp>, String> {
    Ok(app::Shell::new(open(db)?, None).embedded())
}

#[cfg(test)]
mod tests;
