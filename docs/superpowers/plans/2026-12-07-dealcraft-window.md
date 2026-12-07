# dealcraft window Implementation Plan (spec Tier 2)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** The dealcraft desktop window: a Pipedrive / Zoho-style workstation (pipeline board, deals, leads, contacts, organizations, activities, my work, settings) on the suite frame, working the same against the local database or a team host.

**Architecture:** New crate `dealcraft-app` (lib `dealcraft_app` + bin `dealcraft-app`) on `craft_biz_ui::app::Shell`. `DealApp` implements `SuiteApp`. All reads and writes go through a `craft_host::client::CommandSink`: `LocalSink<DealHost>` by default, `RemoteSink` when `DEALCRAFT_SERVER` is set. Views are built from read-only tool results (`deal_board`, `deal_list`, ...), so local and team mode share one code path. Writes go through `Frame::run` / `Frame::form` (palette forms generated from the tool schemas) and are dispatched by the shell into `DealApp::call`.

**Tech Stack:** egui/eframe 0.37 via craft-biz-ui (kanban, table, widgets, palette forms, menus, help), egui_kittest 0.37 for headless UI tests, craft-host client.

**Spec:** `mcp-central-docs/projects/craft-fleet-expansion/specs/2026-12-03-dealcraft-and-craft-host-design.md` (section 2 dealcraft "Window", section 9 Tier 2; team UX from Tier 3: "changed by X", offline banner).

## Global Constraints

- Everything from the core plan's Global Constraints (lints, LF, no em dash, single trunk, docs in the same commit, mock data only).
- High contrast in light and dark (craft-biz-ui theme tokens only, no custom greys), Ctrl+wheel zoom (shell), EN/DE text through `Frame::t`.
- Every MCP tool has a place in the window: `COVERAGE` + `craft_biz_ui::coverage::check` test.
- The window never writes to the database directly; only through `DealApp::call` -> sink.
- No hardcoded machine paths; default DB = the CLI's default (`$DEALCRAFT_DB`, else `%LOCALAPPDATA%\dealcraft\dealcraft.db`, else XDG / HOME).
- Team mode: `DEALCRAFT_SERVER=<url>` (token from `DEALCRAFT_TOKEN` or the credential store, as the CLI). Offline host -> banner "Team host not reachable, read only" and every write refused by the app with that text. Conflict -> toast "Changed by X, reloaded" and reload.

## Review Focus

1. Dragging a deal whose version changed in the meantime (another teammate moved it): toast names the other person, board reloads, nothing is overwritten. Test in Task 2.
2. Host goes away while the window is open: banner appears on the next refresh, writes are refused with a readable message, nothing panics. Test in Task 6.
3. Empty database (first start): every view shows an empty state with a "Load demo data" action, no panic. Test in Task 1.
4. A deal in another currency on the board: card shows its own currency, column totals stay EUR and say how many were left out. Test in Task 2.
5. Very long names and titles do not break layouts (truncate, tooltip). Test in Task 3 (render a 200-char title).

---

## File Structure

```
crates/dealcraft-app/Cargo.toml
crates/dealcraft-app/src/main.rs        main_with(default_db(), open, "deal_demo_seed")
crates/dealcraft-app/src/lib.rs         DealApp, SuiteApp impl, open/open_embedded/default_db, COVERAGE, nav, menus, detail dispatch
crates/dealcraft-app/src/model.rs       view models parsed from tool JSON (BoardModel, DealRow, ...)
crates/dealcraft-app/src/views/mod.rs
crates/dealcraft-app/src/views/pipeline.rs
crates/dealcraft-app/src/views/lists.rs     deals, leads, contacts, organizations tables + detail panels
crates/dealcraft-app/src/views/activities.rs  agenda + my work
crates/dealcraft-app/src/views/settings.rs    owners, pipelines/stages, reassign, GDPR, demo, history, team host info
crates/dealcraft-app/src/tests.rs        kittest + model tests
```
`dealcraft-mcp/src/main.rs` exposes nothing new; shared defaults move to `dealcraft_core::default_db()` (Task 1) so CLI and window agree.

---

### Task 1: Crate, DealApp skeleton, backends, empty states

**Interfaces (produces):**
```rust
pub fn default_db() -> PathBuf;                                   // in dealcraft_core, used by CLI and window
pub enum Backend { Local(LocalSink<DealHost>), Remote(RemoteSink) }
pub struct DealApp { backend: Backend, db_label: String, lang_de: bool, offline: Option<String>, last_event: i64, /* view models */ }
impl DealApp {
    pub fn local(ctx: Ctx, db_label: String) -> DealApp;
    pub fn remote(url: &str, token: &str) -> Result<DealApp, String>;
    pub fn read(&mut self, tool: &str, args: Value) -> Result<Value, String>;   // read-only tools only; sets/clears `offline`
}
pub fn open(db: &Path) -> Result<DealApp, String>;               // DEALCRAFT_SERVER set -> remote
pub fn open_embedded(db: &Path) -> Result<Shell<DealApp>, String>;  // for SMBCraft (Tier 6)
pub const COVERAGE: &[(&str, &str)];
```
SuiteApp: name "DealCraft", id "dealcraft", tone Tone::Green (or the closest suite tone), smoke_tool "deal_status", bus = `Bus::new(Bus::default_root())`, wiring empty (bus events are Tier 4). Nav: Pipeline(0), My work(1), Deals(2), Leads(3), Contacts(4), Organizations(5), Activities(6), Settings(7) with badges (overdue activities: Warn; new leads: Info).

- [ ] Failing tests: `default_db_has_no_machine_paths` (no "D:\\Dev"), `empty_database_renders_every_view` (in-memory, light and dark, views 0..8, frame steps, no panic; text "Load demo data" visible on Pipeline), `smoke_tool_runs` (`app.call("deal_status")` ok), `call_routes_through_sink` (a `deal_add` through `DealApp::call` appears in `read("deal_list")`).
- [ ] Implement; `dealcraft-app --smoke --db <temp>` exits 0 (run once by hand).
- [ ] Commit `feat(app): dealcraft-app crate, DealApp on the suite shell`.

### Task 2: Pipeline board

Kanban columns = stages of the selected pipeline (pipeline picker in the page header when there are several); column title `"<stage> (<prob> %)"`, subtitle line under the board header with EUR total and weighted per stage via `widgets::kpi_row`. Cards: key `D-<id>`, title, meta `[value with currency, expected close]`, assignee owner, badge `("No next step", Warn)` for ids in `no_next_activity`, accent Warn when overdue close date. `Event::Moved` -> `Frame::run("Move", "deal_move", {id, version, stage_id})` with the version from the model; `Event::Add{column}` -> `Frame::form("deal_add", [("stage_id", col)])`; `Event::Select/Open` -> select deal (detail panel from Task 3).
Conflict handling (all views): `DealApp::call` maps a conflict error to `Err("Changed by <who> since you read it; reloaded.")` and reloads.

- [ ] Failing tests: `board_model_from_demo` (5 columns, EUR totals equal `deal_board` numbers, USD deal counted in `other_currency`), `move_event_moves_deal` (feed `Event::Moved` to `on_board_event`, run the shell call, deal now in target stage, version +1), `stale_move_names_other_person` (change the deal through a second actor first; the move returns the "Changed by" message, no write), `usd_card_shows_usd`.
- [ ] Implement. Commit `feat(app): pipeline board with drag to move`.

### Task 3: Deals, leads, contacts, organizations + detail panels

Tables (`craft_biz_ui::table`) with search via `Frame::search` (`app::search_hit`). Detail panel per selection type: deal (fields, stage history timeline, activities with done toggles, buttons Edit / Move / Won / Lost / Reopen / Add activity), lead (Edit / Qualify / Disqualify / Convert), contact (Edit / Add activity / GDPR export / GDPR erase with `run_confirm`), organization (Edit / contacts / deals). Every button uses `Frame::run` or `Frame::form` with `id` and `version` prefilled from the model.

- [ ] Failing tests: `selecting_rows_opens_detail` (each table: select first row -> `has_detail` true and detail renders), `convert_button_prefills_version`, `erase_needs_confirmation` (queued call carries `confirm` text), `long_title_does_not_panic` (200-char deal title renders).
- [ ] Implement. Commit `feat(app): lists and detail panels`.

### Task 4: Activities agenda and My work

Activities: sections Overdue (Warn), Today, Next 7 days, Later / no date; filter "mine / everyone"; checkbox -> `deal_activity_done`; "+ Activity" -> form. My work: `deal_my_work` for the caller (local: user handle; remote: the token's user), KPI row (overdue, today, open deals, new leads), lists with jump to records.

- [ ] Failing tests: `agenda_sections_from_demo` (overdue has the demo's overdue call), `checkbox_marks_done`, `my_work_counts_match_tool`.
- [ ] Implement. Commit `feat(app): activities agenda and my work`.

### Task 5: Settings, menus, coverage

Settings: owners (add / activate / deactivate), pipelines and stages (add pipeline form, stage add / rename / probability / position / delete), reassign (from / to pickers), GDPR (export / erase by contact or lead id), demo data (only when empty), history (last 100 events), team host info (mode, URL, user). Menus: Insert (New deal, lead, contact, organization, activity), Commands (Reassign, Load demo data, GDPR export, GDPR erase), View items for the eight pages. `COVERAGE` lists all 42 tools.

- [ ] Failing tests: `every_tool_has_a_place_in_the_window` (`coverage::check`), `menu_insert_new_deal_opens_form`, `history_lists_events`.
- [ ] Implement. Commit `feat(app): settings, menus and full tool coverage`.

### Task 6: Team mode in the window

`open()` honours `DEALCRAFT_SERVER`; status bar shows "Team host <url> as <user>" or the DB path. Every ~3 s (`ctx.request_repaint_after`) the app checks `events_since(last, 0)` and reloads on news, so teammates' changes appear. Offline: banner at the top of every view, writes refused with "Team host not reachable, read only", retry on the next tick.

- [ ] Failing tests (in-process craft-host as in `dealcraft-mcp/tests/host.rs`): `remote_window_shows_team_data` (deal added by another member visible after reload), `tick_picks_up_teammates_change`, `offline_banner_and_read_only` (dead URL: banner text present, `call("deal_add")` returns the read-only message).
- [ ] Implement. Commit `feat(app): team mode, live refresh and offline banner`.

### Task 7: Docs, screenshot, gates, push

- [ ] README (window section, `dealcraft-app`, `DEALCRAFT_SERVER`), HELP (window walkthrough per page), PRD "Today" and "Honest gaps" updated, CHANGELOG, `docs/screenshot.png` via `dealcraft-app --demo --screenshot docs/screenshot.png` (if the shell supports it headless; otherwise leave the section saying "under construction").
- [ ] Gates: fmt, clippy -D warnings, all tests, no em dash, LF; push `main`.
