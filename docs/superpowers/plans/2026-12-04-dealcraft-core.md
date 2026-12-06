# dealcraft core Implementation Plan (spec Tiers 1 and 3: data, CLI, MCP, team host)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A working dealcraft without a window: leads, organizations, contact people, pipelines, deals, activities, owners, GDPR tools, demo data, as one `dealcraft` binary that is CLI and MCP server, and that a small team can share through craft-host (`dealcraft serve`, `--server`).

**Architecture:** gaincraft's layering. `dealcraft-store` (SQLite WAL, migration runner, every write appends to an `events` table in the same transaction, optimistic `version` on every editable row), `dealcraft-core` (one entry `call_tool(ctx, name, args)`, the tool table with read-only flags, `DealHost: craft_host::HostApp`, demo seed), `dealcraft-mcp` (binary `dealcraft`: curated CLI verbs plus `call`, `mcp`, `serve`, `login`, global `--server`). The window (`dealcraft-app`) is the next plan.

**Tech Stack:** Rust 2021, rusqlite 0.43 (`bundled`, `backup`), chrono 0.4, serde_json, thiserror 2, clap 4.5, craft-biz (Money, bus later, mcp loop, confinement), craft-host (path dep, `../craft-biz/crates/craft-host`).

**Spec:** `D:\Dev\repos\mcp-central-docs\projects\craft-fleet-expansion\specs\2026-12-03-dealcraft-and-craft-host-design.md` (sections 2 "dealcraft", 4, 5, 8, 9 Tiers 1 and 3). Out of scope here, own plans later: window (Tier 2), quotes, mail ingest, bus events (Tier 4), forecast, reports, importers (Tier 5), SMBCraft (Tier 6), release (Tier 7).

## Global Constraints

- `unsafe_code = "forbid"`; clippy denies `unwrap_used`, `expect_used`, `panic`, `todo`, `unimplemented` outside tests (`clippy.toml`: allow-unwrap/expect-in-tests; test modules `#[allow(clippy::panic)]`).
- LF only (`.gitattributes` `* text=auto eol=lf`), no em dash anywhere, single trunk `main`.
- Money is i64 cents; input strings parsed with `craft_biz::Money::parse_de` ("12.500,00"); negative values refused. Currency is 3 uppercase ASCII letters, default `EUR`. Totals count EUR only; other currencies are listed with a count and a note, never converted.
- Contact data is business data only: name, role, business e-mail, business phone, organization. No free-form "private" fields. Every contact and lead has `source` (free text, max 80) and `lawful_basis` in {`legitimate_interest`, `consent`, `contract`}, default `legitimate_interest`.
- No outbound messages of any kind. No per-person activity counts or rankings anywhere (no tool returns "activities logged per owner").
- Every editable row carries `version` (starts 1, +1 per write) and `updated_by`; a write with a stale version fails with `CrmError::Conflict { current, changed_by }`, which core turns into `craft_host::conflict(current, changed_by)`.
- Owner handle = actor without its `user:` / `agent:` prefix (`user:alice` -> `alice`).
- Demo data only via `deal_demo_seed`, only on an empty database, marked DEMO, `.example` domains, mock names (Joe Mocky, Hannes Mockinger, ...), organisations matching the gaincraft demo where they overlap.
- Host port: **14135** (`dealcraft serve` default), registered in `mcp-central-docs/operations/WEBAPP_PORTS.md` in the task that first uses it.
- PRD starts with the standard craft disclaimer block (not for piracy, DRM breaking, grey-source metadata, torrenting).
- Commit trailer: `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>` and `Claude-Session: https://claude.ai/code/session_018dTunmXmCi9gS213famAfU`.
- Docs in the same commit as behaviour: README, HELP.md, docs/PRD.md, docs/TOOLS.md (generated), CHANGELOG.md.

## Review Focus

1. GDPR erase of a contact who appears on deals, activities and in the history: contact and its contact-only activities gone, deals kept with `contact_id` cleared, every history payload that names the contact or its e-mail replaced by `{"erased": true}`. Test in Task 5.
2. Two team members move the same deal from stale versions through the host: one wins, the other gets 409 naming the winner. Test in Task 8.
3. Converting a lead whose e-mail or domain already exists links to the existing contact / organization instead of creating duplicates; converting twice is refused. Test in Task 4.
4. Deleting a stage that still holds deals is refused; deleting the last stage of a pipeline is refused. Test in Task 3.
5. A board with deals in EUR and USD: EUR total and weighted total exclude USD, the column reports `other_currency_count`. Test in Task 3.

---

## File Structure

```
dealcraft/
  .gitattributes .gitignore clippy.toml justfile AGENTS.md README.md HELP.md CHANGELOG.md CHANGELOG_LATEST.md
  .githooks/commit-msg                      copied from gaincraft
  Cargo.toml                                workspace
  docs/PRD.md docs/TOOLS.md
  crates/dealcraft-store/src/lib.rs         Crm, CrmError, open, versions, events, backup
  crates/dealcraft-store/src/migrate.rs     MIGRATIONS, upgrade (taskcraft pattern)
  crates/dealcraft-store/src/schema.rs      SCHEMA_V1 SQL
  crates/dealcraft-store/src/people.rs      owners, organizations, contacts
  crates/dealcraft-store/src/pipeline.rs    pipelines, stages, deals, stage history, board
  crates/dealcraft-store/src/leads.rs       leads, round robin, convert
  crates/dealcraft-store/src/activities.rs  activities, due filters, no-next-activity
  crates/dealcraft-store/src/gdpr.rs        export and erase
  crates/dealcraft-store/tests/*.rs
  crates/dealcraft-core/src/lib.rs          Ctx, call_tool, handle()
  crates/dealcraft-core/src/tools.rs        TOOLS table, tools(), is_read_only()
  crates/dealcraft-core/src/host.rs         DealHost: HostApp
  crates/dealcraft-core/src/demo.rs         demo_seed
  crates/dealcraft-core/tests/tools.rs
  crates/dealcraft-mcp/src/main.rs          binary `dealcraft`
  crates/dealcraft-mcp/tests/host.rs
```

---

### Task 1: Repo, workspace, schema v1 and migration runner

**Files:** everything under "File Structure" at top level; `crates/dealcraft-store/src/{lib.rs,schema.rs,migrate.rs}`.

**Interfaces:**
- Produces:
  ```rust
  pub const SCHEMA_VERSION: i64 = 1;
  pub enum CrmError { Db(String), Invalid(String), NotFound(String), Conflict { current: serde_json::Value, changed_by: String } }
  pub type Result<T> = std::result::Result<T, CrmError>;
  pub struct Crm { /* conn */ }
  impl Crm {
      pub fn open(path: &Path) -> Result<Crm>;          // creates or upgrades; refuses newer schema
      pub fn open_memory() -> Result<Crm>;
      pub fn schema_version(&self) -> Result<i64>;
      pub fn backup_to(&self, dest: &Path) -> Result<()>;   // rusqlite online backup; refuses existing dest
      pub fn events_since(&self, since: i64, limit: usize) -> Result<Vec<Event>>;
  }
  pub struct Event { pub id: i64, pub at: String, pub actor: String, pub kind: String, pub entity: String, pub entity_id: Option<i64>, pub payload: serde_json::Value } // Serialize
  pub(crate) fn record(tx: &Transaction, actor: &str, kind: &str, entity: &str, entity_id: Option<i64>, payload: Value) -> Result<()>;
  ```
  Schema v1 tables: `meta(key PK, value)`, `owners(handle PK, display, active, rr_last)`, `organizations`, `contacts`, `leads`, `pipelines`, `stages`, `deals`, `deal_stage_history`, `activities`, `events`. Editable tables have `version INTEGER NOT NULL DEFAULT 1`, `updated_by TEXT NOT NULL`, `created_at`, `updated_at`. `contacts.email` and `organizations.domain` stored lowercased with partial UNIQUE indexes (`WHERE email IS NOT NULL`). CHECKs: `lawful_basis`, `leads.status IN ('new','qualified','disqualified','converted')`, `deals.status IN ('open','won','lost')`, `stages.probability BETWEEN 0 AND 100`, `activities.kind IN ('call','meeting','task','email','note')`, `value_cents >= 0`, `length(currency)=3`.

- [ ] **Step 1:** `git init` at `D:\Dev\repos\dealcraft`, `core.hooksPath .githooks`; workspace `Cargo.toml` like gaincraft (version 0.1.0, same lints, deps: craft-biz and craft-host by path, rusqlite `["bundled","backup"]`, chrono, serde, serde_json, thiserror, clap). `.gitattributes`, `.gitignore` (`/target`, `*.db*`, `*.bak`, `.superpowers/`), `clippy.toml`, `justfile` (check, test, fmt-check, docs, run-mcp, serve), `AGENTS.md` (gaincraft structure: layout, invariants from Global Constraints, docs list, LF, single trunk, no em dash, gates, documentation preservation section copied verbatim), stub README/HELP/PRD/CHANGELOG with the disclaimer.
- [ ] **Step 2: Failing tests** `crates/dealcraft-store/tests/schema.rs`:
  - `fresh_database_is_current`: `Crm::open(tmp)` then `schema_version() == SCHEMA_VERSION`.
  - `newer_database_refused`: set `meta.schema_version` to 99 with plain rusqlite, reopen -> `Err(CrmError::Invalid(m))` with `m` containing `"newer"`.
  - `checks_enforced`: raw INSERTs violating each CHECK listed above fail.
  - `backup_refuses_existing_file`: `backup_to(existing)` is `Invalid`; to a new path creates a file that opens with `schema_version() == 1`.
- [ ] **Step 3:** Run `cargo test -p dealcraft-store --test schema`. Expected: FAIL (crate items missing).
- [ ] **Step 4:** Implement. Migration runner copied in shape from `taskcraft-store/src/migrate.rs` with an empty `MIGRATIONS` list (`VACUUM INTO` backup logic kept for future steps).
- [ ] **Step 5:** Run, expect PASS; clippy and fmt clean.
- [ ] **Step 6:** Commit `feat(store): schema v1 and migration runner`.

### Task 2: Owners, organizations, contacts

**Files:** `crates/dealcraft-store/src/people.rs`; Test `crates/dealcraft-store/tests/people.rs`

**Interfaces:**
- Consumes: `Crm`, `record`, `CrmError::Conflict`.
- Produces (all writes take `actor: &str` and record one event):
  ```rust
  pub struct Owner { pub handle: String, pub display: String, pub active: bool }
  pub fn owner_upsert(&mut self, handle: &str, display: &str, actor: &str) -> Result<Owner>;
  pub fn owner_set_active(&mut self, handle: &str, active: bool, actor: &str) -> Result<Owner>;
  pub fn owner_list(&self) -> Result<Vec<Owner>>;

  pub enum LawfulBasis { LegitimateInterest, Consent, Contract }   // serde snake_case
  pub struct Org { pub id: i64, pub name: String, pub domain: Option<String>, pub phone: Option<String>, pub owner: Option<String>, pub notes: String, pub version: i64, pub updated_by: String }
  pub struct NewOrg { pub name: String, pub domain: Option<String>, pub phone: Option<String>, pub owner: Option<String>, pub notes: String }
  pub struct OrgPatch { pub name: Option<String>, pub domain: Option<Option<String>>, pub phone: Option<Option<String>>, pub owner: Option<Option<String>>, pub notes: Option<String> }
  pub fn org_add(&mut self, o: &NewOrg, actor: &str) -> Result<Org>;
  pub fn org_update(&mut self, id: i64, version: i64, p: &OrgPatch, actor: &str) -> Result<Org>;
  pub fn org_get(&self, id: i64) -> Result<Org>;
  pub fn org_find(&self, query: &str) -> Result<Vec<Org>>;      // name contains (case-insensitive) or exact domain
  pub fn org_list(&self) -> Result<Vec<Org>>;

  pub struct Contact { pub id: i64, pub org_id: Option<i64>, pub first_name: String, pub last_name: String, pub role: Option<String>, pub email: Option<String>, pub phone: Option<String>, pub owner: Option<String>, pub source: String, pub lawful_basis: LawfulBasis, pub notes: String, pub version: i64, pub updated_by: String }
  pub struct NewContact { pub org_id: Option<i64>, pub first_name: String, pub last_name: String, pub role: Option<String>, pub email: Option<String>, pub phone: Option<String>, pub owner: Option<String>, pub source: String, pub lawful_basis: LawfulBasis, pub notes: String }
  pub struct ContactPatch { /* Option / Option<Option> per field, same names */ }
  pub fn contact_add(&mut self, c: &NewContact, actor: &str) -> Result<Contact>;
  pub fn contact_update(&mut self, id: i64, version: i64, p: &ContactPatch, actor: &str) -> Result<Contact>;
  pub fn contact_get(&self, id: i64) -> Result<Contact>;
  pub fn contact_list(&self, org_id: Option<i64>) -> Result<Vec<Contact>>;
  pub fn contact_by_email(&self, email: &str) -> Result<Option<Contact>>;
  pub fn org_by_domain(&self, domain: &str) -> Result<Option<Org>>;
  ```
  Rules: names 1-120 chars; e-mail must contain one `@` and a dot after it, lowercased; domain lowercased, no scheme or path; a contact added without `org_id` whose e-mail domain matches an organization's domain is linked to it; `owner` must be an active owner handle or None.

- [ ] **Step 1: Failing tests**: `owner_upsert_and_deactivate`; `org_domain_unique_case_insensitive` (`Mock.Example` then `mock.example` -> Invalid "exists"); `contact_email_unique_and_lowercased`; `contact_autolinks_org_by_domain` (org `mockingbird.example`, contact `anna@mockingbird.example` gets that `org_id`); `stale_version_conflicts` (update with version 1 twice: second -> `Conflict { current.version == 2, changed_by == "user:alice" }`); `owner_must_exist_and_be_active`; `invalid_email_refused` (`"x"`, `"a@b"`); every write leaves exactly one new `events` row with the right `kind` (`owner.upserted`, `org.added`, `org.updated`, `contact.added`, `contact.updated`).
- [ ] **Step 2:** Run `cargo test -p dealcraft-store --test people`. Expect FAIL.
- [ ] **Step 3:** Implement. Version check: `UPDATE ... WHERE id=? AND version=?`; zero rows -> read current row, return `Conflict` (or `NotFound` if no row).
- [ ] **Step 4:** Run, expect PASS. **Step 5:** Commit `feat(store): owners, organizations and contact people`.

### Task 3: Pipelines, stages, deals, board

**Files:** `crates/dealcraft-store/src/pipeline.rs`; Test `tests/pipeline.rs`

**Interfaces:**
- Produces:
  ```rust
  pub struct Stage { pub id: i64, pub pipeline_id: i64, pub name: String, pub position: i64, pub probability: u8 }
  pub struct Pipeline { pub id: i64, pub name: String, pub stages: Vec<Stage> }   // stages ordered by position
  pub fn pipeline_add(&mut self, name: &str, stages: &[(&str, u8)], actor: &str) -> Result<Pipeline>;  // >= 1 stage
  pub fn pipeline_list(&self) -> Result<Vec<Pipeline>>;
  pub fn stage_add(&mut self, pipeline_id: i64, name: &str, probability: u8, position: Option<i64>, actor: &str) -> Result<Stage>;
  pub fn stage_update(&mut self, stage_id: i64, name: Option<&str>, probability: Option<u8>, position: Option<i64>, actor: &str) -> Result<Stage>;
  pub fn stage_delete(&mut self, stage_id: i64, actor: &str) -> Result<()>;  // refused if deals reference it or it is the last stage

  pub enum DealStatus { Open, Won, Lost }   // serde lowercase
  pub struct Deal { pub id: i64, pub title: String, pub pipeline_id: i64, pub stage_id: i64, pub org_id: Option<i64>, pub contact_id: Option<i64>,
      pub value_cents: i64, pub currency: String, pub expected_close: Option<NaiveDate>, pub owner: Option<String>, pub status: DealStatus,
      pub lost_reason: Option<String>, pub closed_on: Option<NaiveDate>, pub commit: bool, pub recurring_months: Option<i64>,
      pub version: i64, pub updated_by: String }
  pub struct NewDeal { pub title: String, pub pipeline_id: Option<i64>, pub stage_id: Option<i64>, pub org_id: Option<i64>, pub contact_id: Option<i64>,
      pub value_cents: i64, pub currency: Option<String>, pub expected_close: Option<NaiveDate>, pub owner: Option<String>, pub recurring_months: Option<i64> }
  pub struct DealPatch { pub title: Option<String>, pub org_id: Option<Option<i64>>, pub contact_id: Option<Option<i64>>, pub value_cents: Option<i64>,
      pub currency: Option<String>, pub expected_close: Option<Option<NaiveDate>>, pub owner: Option<Option<String>>, pub commit: Option<bool>, pub recurring_months: Option<Option<i64>> }
  pub struct DealFilter { pub pipeline_id: Option<i64>, pub stage_id: Option<i64>, pub owner: Option<String>, pub status: Option<DealStatus>, pub org_id: Option<i64>, pub contact_id: Option<i64> }
  pub struct StageChange { pub deal_id: i64, pub from_stage: Option<i64>, pub to_stage: i64, pub at: String, pub actor: String }
  pub struct Column { pub stage: Stage, pub deals: Vec<Deal>, pub total_cents: i64, pub weighted_cents: i64, pub other_currency_count: usize }
  pub struct Board { pub pipeline: Pipeline, pub columns: Vec<Column> }

  pub fn deal_add(&mut self, d: &NewDeal, actor: &str) -> Result<Deal>;            // default: first pipeline by id, its first stage; records first StageChange (from None)
  pub fn deal_update(&mut self, id: i64, version: i64, p: &DealPatch, actor: &str) -> Result<Deal>;
  pub fn deal_move(&mut self, id: i64, version: i64, stage_id: i64, actor: &str) -> Result<Deal>;   // open deals only; stage in same pipeline
  pub fn deal_win(&mut self, id: i64, version: i64, on: NaiveDate, actor: &str) -> Result<Deal>;
  pub fn deal_lose(&mut self, id: i64, version: i64, reason: &str, on: NaiveDate, actor: &str) -> Result<Deal>;  // reason 3-200 chars
  pub fn deal_reopen(&mut self, id: i64, version: i64, actor: &str) -> Result<Deal>;
  pub fn deal_get(&self, id: i64) -> Result<Deal>;
  pub fn deal_list(&self, f: &DealFilter) -> Result<Vec<Deal>>;
  pub fn deal_history(&self, id: i64) -> Result<Vec<StageChange>>;
  pub fn board(&self, pipeline_id: i64) -> Result<Board>;    // open deals only; weighted = sum(value * probability / 100), rounded half away from zero per deal
  ```
  `Crm::open` on a fresh database creates pipeline "Sales" with stages Lead in 10, Contact made 20, Proposal 50, Negotiation 75, Commit 90 (one event `pipeline.added`, actor `system`).

- [ ] **Step 1: Failing tests**: `default_pipeline_exists`; `deal_defaults_to_first_stage_and_records_history`; `move_records_history_and_refuses_other_pipeline`; `win_lose_reopen` (lose needs reason, closed deal cannot move, reopen sets status open and clears `closed_on`/`lost_reason`); `stage_delete_rules` (with a deal -> Invalid "has deals"; last stage -> Invalid "last stage"); `board_totals_eur_only` (EUR 10.000,00 at 50 % and 2.500,00 at 50 % plus USD 1.000,00: total 1250000, weighted 625000, other_currency_count 1); `negative_value_and_bad_currency_refused` (`-1`, `"eur"`, `"EURO"`); `deal_conflict_names_winner`.
- [ ] **Step 2:** Run `cargo test -p dealcraft-store --test pipeline`. Expect FAIL. **Step 3:** Implement. **Step 4:** PASS. **Step 5:** Commit `feat(store): pipelines, stages, deals and board`.

### Task 4: Leads and activities

**Files:** `crates/dealcraft-store/src/{leads.rs,activities.rs}`; Tests `tests/leads.rs`, `tests/activities.rs`

**Interfaces:**
- Produces:
  ```rust
  pub enum LeadStatus { New, Qualified, Disqualified, Converted }
  pub struct Lead { pub id: i64, pub title: String, pub person_name: Option<String>, pub org_name: Option<String>, pub email: Option<String>, pub phone: Option<String>,
      pub source: String, pub lawful_basis: LawfulBasis, pub status: LeadStatus, pub disqualify_reason: Option<String>, pub owner: Option<String>,
      pub converted_deal_id: Option<i64>, pub notes: String, pub version: i64, pub updated_by: String }
  pub struct NewLead { pub title: String, pub person_name: Option<String>, pub org_name: Option<String>, pub email: Option<String>, pub phone: Option<String>,
      pub source: String, pub lawful_basis: LawfulBasis, pub owner: Option<String>, pub notes: String }
  pub struct LeadPatch { /* same fields optional, plus status: Option<LeadStatus> limited to New/Qualified */ }
  pub struct Convert { pub deal_title: Option<String>, pub value_cents: i64, pub currency: Option<String>, pub pipeline_id: Option<i64>, pub expected_close: Option<NaiveDate> }
  pub struct Converted { pub org: Option<Org>, pub contact: Option<Contact>, pub deal: Deal, pub reused_org: bool, pub reused_contact: bool }
  pub fn lead_add(&mut self, l: &NewLead, actor: &str) -> Result<Lead>;    // owner None -> next active owner round robin (owners.rr_last), else stays None
  pub fn lead_update(&mut self, id: i64, version: i64, p: &LeadPatch, actor: &str) -> Result<Lead>;
  pub fn lead_disqualify(&mut self, id: i64, version: i64, reason: &str, actor: &str) -> Result<Lead>;
  pub fn lead_convert(&mut self, id: i64, version: i64, c: &Convert, actor: &str) -> Result<Converted>;  // one transaction
  pub fn lead_get(&self, id: i64) -> Result<Lead>;
  pub fn lead_list(&self, status: Option<LeadStatus>, owner: Option<&str>) -> Result<Vec<Lead>>;

  pub enum ActivityKind { Call, Meeting, Task, Email, Note }
  pub struct Activity { pub id: i64, pub kind: ActivityKind, pub subject: String, pub due_date: Option<NaiveDate>, pub due_time: Option<String>, pub duration_min: Option<i64>,
      pub done: bool, pub done_on: Option<NaiveDate>, pub owner: Option<String>, pub deal_id: Option<i64>, pub contact_id: Option<i64>, pub org_id: Option<i64>, pub lead_id: Option<i64>,
      pub notes: String, pub version: i64, pub updated_by: String }
  pub struct NewActivity { /* kind, subject, due_date, due_time ("HH:MM"), duration_min, owner, deal_id, contact_id, org_id, lead_id, notes */ }
  pub struct ActivityPatch { /* optional fields */ }
  pub enum Due { Today, Overdue, Week, All }
  pub struct ActivityFilter { pub owner: Option<String>, pub due: Due, pub include_done: bool, pub deal_id: Option<i64>, pub contact_id: Option<i64>, pub org_id: Option<i64>, pub lead_id: Option<i64> }
  pub fn activity_add(&mut self, a: &NewActivity, actor: &str) -> Result<Activity>;   // at least one link; a note is created done
  pub fn activity_update(&mut self, id: i64, version: i64, p: &ActivityPatch, actor: &str) -> Result<Activity>;
  pub fn activity_done(&mut self, id: i64, version: i64, done: bool, on: NaiveDate, actor: &str) -> Result<Activity>;
  pub fn activity_list(&self, f: &ActivityFilter, today: NaiveDate) -> Result<Vec<Activity>>;  // ordered by due_date, due_time, id; undated last
  pub fn deals_without_next_activity(&self, today: NaiveDate) -> Result<Vec<i64>>;  // open deals with no undone activity dated today or later (undated undone counts as next)
  pub fn reassign(&mut self, from: &str, to: &str, actor: &str) -> Result<serde_json::Value>;  // open leads, open deals, undone activities; {"leads":n,"deals":n,"activities":n}
  ```
  Convert rules: refuses status `converted` or `disqualified`; org reused by lead e-mail domain or exact org name (case-insensitive), else created when `org_name` is set; contact reused by e-mail, else created when `person_name` is set (split on the last space into first/last); deal title default = lead title; lead -> `converted`, `converted_deal_id` set; open activities of the lead are linked to the new deal.

- [ ] **Step 1: Failing tests**: `round_robin_assigns_in_turn` (owners a, b, c active; 4 leads -> a, b, c, a; deactivated b skipped); `no_owners_leaves_unassigned`; `convert_creates_org_contact_deal`; `convert_reuses_existing` (existing contact by e-mail and org by domain: `reused_org && reused_contact`, counts unchanged); `convert_twice_refused`; `disqualify_needs_reason_and_blocks_convert`; `activity_needs_link`; `due_filters` (fixed today 2026-12-04: overdue = undone before today; today; week = today..today+6; done excluded unless include_done); `no_next_activity` (deal with only a done activity is listed; adding an undone one due tomorrow removes it); `reassign_moves_open_items_only` (won deal and done activity stay).
- [ ] **Step 2:** Run both test files. Expect FAIL. **Step 3:** Implement. **Step 4:** PASS. **Step 5:** Commit `feat(store): leads with round robin and convert, activities`.

### Task 5: GDPR export and erase

**Files:** `crates/dealcraft-store/src/gdpr.rs`; Test `tests/gdpr.rs`

**Interfaces:**
- Produces:
  ```rust
  pub fn gdpr_export_contact(&self, id: i64) -> Result<serde_json::Value>; // {"contact", "organization", "deals", "activities", "history"}
  pub fn gdpr_export_lead(&self, id: i64) -> Result<serde_json::Value>;    // {"lead", "activities", "history"}
  pub fn gdpr_erase_contact(&mut self, id: i64, actor: &str) -> Result<serde_json::Value>; // {"activities_deleted", "deals_unlinked", "history_scrubbed"}
  pub fn gdpr_erase_lead(&mut self, id: i64, actor: &str) -> Result<serde_json::Value>;
  ```
  Erase, one transaction: delete activities linked to the person only (no deal or org link); clear `deals.contact_id` / keep deals; delete the row; every `events` row whose `entity_id` is the person (entity `contact`/`lead`) or whose payload text contains the person's e-mail or full name gets payload `{"erased": true}`; then record `contact.erased` / `lead.erased` with payload `{}`.

- [ ] **Step 1: Failing tests**: `export_contains_everything` (contact with 2 deals, 3 activities: counts match, history includes `contact.added`); `erase_contact` (afterwards: `contact_get` NotFound; contact-only activity gone, activity also linked to a deal stays with `contact_id` NULL; deals keep with `contact_id` None; no `events.payload` contains the e-mail or the full name, checked with `LIKE`); `erase_lead_same_rules`; `erase_unknown_is_not_found`.
- [ ] **Step 2:** Run. Expect FAIL. **Step 3:** Implement. **Step 4:** PASS. **Step 5:** Commit `feat(store): GDPR export and erase`.

### Task 6: Core: tool table, call_tool, demo seed

**Files:** `crates/dealcraft-core/src/{lib.rs,tools.rs,demo.rs}`; Test `crates/dealcraft-core/tests/tools.rs`

**Interfaces:**
- Consumes: all store APIs above.
- Produces:
  ```rust
  pub const APP: &str = "dealcraft";
  pub const VERSION: &str = env!("CARGO_PKG_VERSION");
  pub struct Ctx { pub crm: Crm, pub actor: String, pub today: Option<NaiveDate> }  // today None = Local::now
  pub fn handle(actor: &str) -> String;                                           // strips "user:" / "agent:"
  pub fn call_tool(ctx: &mut Ctx, name: &str, args: &Value) -> Result<Value, String>; // CrmError::Conflict -> craft_host::conflict(..)
  pub fn tools() -> Vec<Value>;                     // craft_biz::mcp::tool descriptors, in TOOLS order
  pub fn is_read_only(name: &str) -> bool;
  pub fn demo_seed(ctx: &mut Ctx) -> Result<Value, String>;
  ```
  Tools (read-only marked RO). Money args are DE strings (`"12.500,00"`), dates `DD.MM.YYYY` or ISO, versions integers:
  `deal_status` RO (counts, open pipeline EUR total/weighted, overdue activities, deals without next activity),
  `deal_my_work` RO (for `owner` or the caller's handle: activities overdue/today/next 7 days, open deals, new leads),
  `deal_owner_list` RO, `deal_owner_upsert`, `deal_owner_active`,
  `deal_org_list` RO, `deal_org_show` RO (org, contacts, deals, activities), `deal_org_add`, `deal_org_update`,
  `deal_contact_list` RO, `deal_contact_show` RO, `deal_contact_add`, `deal_contact_update`,
  `deal_lead_list` RO, `deal_lead_show` RO, `deal_lead_add`, `deal_lead_update`, `deal_lead_disqualify`, `deal_lead_convert`,
  `deal_pipeline_list` RO, `deal_pipeline_add`, `deal_stage_add`, `deal_stage_update`, `deal_stage_delete`,
  `deal_list` RO, `deal_show` RO (deal, org, contact, stage history, activities, `next_activity`), `deal_board` RO, `deal_add`, `deal_update`, `deal_move`, `deal_win`, `deal_lose`, `deal_reopen`,
  `deal_activity_list` RO, `deal_activity_add`, `deal_activity_update`, `deal_activity_done`,
  `deal_reassign`, `deal_gdpr_export` RO (`contact` or `lead` id), `deal_gdpr_erase` (`contact` or `lead` id, `confirm: true` required),
  `deal_history` RO (`since`, `limit` <= 500), `deal_demo_seed`.
  Owner args default to the caller's handle on `deal_add`, `deal_activity_add` (not on leads: leads use round robin). The caller's handle is upserted as an active owner on its first write.

- [ ] **Step 1: Failing tests** (all through `call_tool`): `every_tool_is_listed_and_flagged` (`tools()` names == TOOLS names, each has `is_read_only` decided; all RO names start with listed read prefixes); `read_only_tools_do_not_write` (for each RO tool with valid args, `events_since(0)` count unchanged); `money_and_dates_parse_de` (`deal_add` value `"12.500,00"`, expected_close `"31.12.2026"` -> 1250000 and 2026-12-31); `conflict_is_host_conflict` (stale `deal_move` -> `craft_host::parse_conflict(&err)` is Some with `changed_by`); `actor_becomes_owner` (actor `user:alice`, `deal_add` without owner -> owner `alice`, `deal_owner_list` contains alice); `my_work_for_caller`; `gdpr_erase_needs_confirm`; `demo_seed_only_on_empty` (second call -> Err containing "not empty"; seeded orgs use `.example` and names contain "DEMO" or mock names); one happy-path call for every write tool in a single scenario test `full_sales_flow` (lead -> convert -> activity -> move -> win, lead -> disqualify, deal -> lose -> reopen).
- [ ] **Step 2:** Run `cargo test -p dealcraft-core`. Expect FAIL. **Step 3:** Implement. **Step 4:** PASS. **Step 5:** Commit `feat(core): tool catalog, call_tool and demo seed`.

### Task 7: The `dealcraft` binary: CLI and MCP

**Files:** `crates/dealcraft-mcp/src/main.rs`; `docs/TOOLS.md`; Test `crates/dealcraft-mcp/tests/cli.rs`

**Interfaces:**
- Produces CLI: global `--db <path>` (default `$DEALCRAFT_DB` or `%LOCALAPPDATA%\dealcraft\dealcraft.db`), `--json`, `--allow-path` (repeatable). Verbs: `status`, `my`, `board [--pipeline N]`, `deals [--owner] [--status]`, `deal <id>`, `deal-add <title> [--value] [--org] [--contact] [--close] [--owner]`, `move <id> <stage> --version V`, `win <id> --version V`, `lose <id> --reason R --version V`, `leads`, `lead-add <title> [...]`, `convert <id> --version V [--value]`, `activities [--due today|overdue|week|all]`, `activity-add <kind> <subject> [--deal|--contact|--org|--lead] [--due]`, `done <id> --version V`, `orgs`, `contacts`, `history [--since]`, `demo-seed`, plus `call <tool> [--args JSON]` for every tool, `tools [--markdown]`, `mcp`. Actor: `user:<USERNAME>` in CLI, `agent:mcp` in MCP mode.
- MCP host: implements `craft_biz::mcp::ToolHost` over `call_tool`; `tools()` from core.

- [ ] **Step 1: Failing tests** (spawn the built binary with `env!("CARGO_BIN_EXE_dealcraft")`, temp db): `mcp_probe` (initialize, tools/list count == core `tools().len()`, tools/call `deal_status`, stdout lines all parse as JSON); `cli_json_parity` (`dealcraft --json deal-add "Mock deal" --value 1.000,00` equals `call deal_add --args {...}` minus ids); `tools_doc_is_current` (`docs/TOOLS.md` equals `tools_markdown(APP, &tools())` via `docs_in_sync`).
- [ ] **Step 2:** Run. Expect FAIL. **Step 3:** Implement; `just docs` writes TOOLS.md. **Step 4:** PASS. **Step 5:** Commit `feat(cli): dealcraft binary, CLI verbs and MCP server`.

### Task 8: Team mode through craft-host

**Files:** `crates/dealcraft-core/src/host.rs`; Modify `crates/dealcraft-mcp/src/main.rs`; Test `crates/dealcraft-mcp/tests/host.rs`; Modify `D:\Dev\repos\mcp-central-docs\operations\WEBAPP_PORTS.md`

**Interfaces:**
- Consumes: `craft_host::{HostApp, serve, bootstrap_owner, HostConfig, smoke, client::{CommandSink, LocalSink, RemoteSink, SinkError}, tokens}`.
- Produces:
  ```rust
  pub struct DealHost { pub ctx: Ctx }
  impl craft_host::HostApp for DealHost   // name APP, tools(), is_read_only, call sets ctx.actor then call_tool, events_since -> Crm::events_since as JSON, backup_to -> Crm::backup_to
  ```
  CLI: `dealcraft serve [--port 14135] [--bind 127.0.0.1] [--smoke] [--owner <name>]` (users DB `<db>.users.db`, data dir `<db dir>\host`; prints the owner token once when the users DB is new). `dealcraft login --server <url> --token <ch_...>` (checks with `deal_status`, then `tokens::save_token(APP, url, token)`). Global `--server <url>`: every verb and `mcp` go through `RemoteSink` with the saved token; `SinkError::Offline` prints "host not reachable" and exits 3, `Conflict` prints "changed by X, reload" and exits 4.

- [ ] **Step 1: Failing tests** in `tests/host.rs` (in-process: `serve(DealHost{..}, cfg on 127.0.0.1:0)`, tokens via `host_user_create`, calls via `RemoteSink`):
  - `smoke_passes` (`craft_host::smoke(DealHost::new_memory())["ok"] == true`).
  - `two_members_conflict_on_move`: alice and bob read deal v1; alice `deal_move` ok; bob `deal_move` version 1 -> `SinkError::Conflict` with `changed_by == "user:alice"`.
  - `viewer_cannot_write`: viewer `deal_board` ok, `deal_add` -> Forbidden.
  - `owner_is_member_handle`: bob `deal_add` without owner -> owner `bob`; `deal_my_work` as bob lists it.
  - `history_feed_wakes`: `events_since(last, 10)` returns after alice's `deal_add` in < 2 s.
  - `backup_via_host`: `host_backup` file opens as a Crm with the same deal count.
- [ ] **Step 2:** Run `cargo test -p dealcraft-mcp --test host`. Expect FAIL. **Step 3:** Implement; register `| 14135 | DealCraft | `dealcraft serve --port 14135` craft-host team server (POST /cmd, GET /events). Not a web UI. |` in WEBAPP_PORTS.md (commit that file in mcd). **Step 4:** PASS. Also run once by hand on Goliath: `dealcraft serve --smoke` exits 0. **Step 5:** Commit `feat: team mode through craft-host (serve, login, --server)`.

### Task 9: Docs, gates, GitHub

**Files:** README.md, HELP.md, docs/PRD.md, CHANGELOG.md, CHANGELOG_LATEST.md, AGENTS.md

- [ ] **Step 1:** README: what dealcraft is (sales CRM for a small team, replaces Zoho CRM / Pipedrive / HubSpot Sales for the 2-10 person case), status (v0.1.0: data, CLI, MCP, team host; window, quotes, mail, bus, forecast, import, SMBCraft not built yet), install from source, MCP config, team mode in five lines, link to HELP and PRD. HELP.md: day-to-day workflows (morning "my", lead to deal, moving deals, winning/losing, team host setup with roles, GDPR export/erase, the works-council note on per-person reports). PRD: disclaimer block at top, purpose, users, scope today, boundaries (non-goals and anti-goals from the spec), honest gaps, next plans. CHANGELOG entries.
- [ ] **Step 2:** Gates: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --all-features -- -D warnings`, `cargo test --workspace`, MCP probe test green, no em dash (`Select-String` for U+2014 over the repo), LF only, `git status` clean.
- [ ] **Step 3:** Create the GitHub repo `sandraschi/dealcraft` (public, like gaincraft) with `gh repo create sandraschi/dealcraft --public --source . --push`, then confirm `git log origin/main -1` equals local HEAD.
