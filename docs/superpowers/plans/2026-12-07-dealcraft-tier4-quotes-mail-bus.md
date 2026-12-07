# dealcraft Tier 4a: quotes, mail, bus (dealcraft side) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Quotes with versions and a Typst PDF, mail logging from .eml/maildir plus .eml drafts, and the craft bus (emit on win / quote accept / contract request / task; drain web-to-lead and gaincraft renewal/expansion) inside dealcraft.

**Architecture:** Schema v2 migration adds `quotes`, `quote_lines`, `mail_log`, `bus_seen` and `pipelines.send_tasks`. Store owns data and totals; core owns parsing (.eml via `mail-parser`), drafting (`mail-builder`), Typst rendering (CLI, contractcraft pattern) and the bus (`craft_biz::Bus`, optional on `Ctx`). Receivers in gaincraft, contractcraft, billcraft and the senders in formcraft/gaincraft are Tier 4b (separate plan); this plan fixes the payload contracts they implement.

**Tech Stack:** Rust 2021, rusqlite 0.43, mail-parser 1, mail-builder 2, craft-biz Bus, Typst CLI (optional at runtime), egui via craft-biz-ui.

**Spec:** D:\Dev\repos\mcp-central-docs\projects\craft-fleet-expansion\specs\2026-12-03-dealcraft-and-craft-host-design.md (Tier 4 section)

## Global Constraints

- No em dash anywhere; LF line endings; no hardcoded D:\ paths in shipped code.
- Money in integer cents; quantities in thousandths (`qty_milli`); discount in basis points (0..=10000).
- AT VAT rates only: 0, 10, 13, 20 (percent).
- dealcraft never sends mail; drafts are .eml files.
- No fake PDF: missing Typst gives an install hint (`winget install --id Typst.Typst` or `DEALCRAFT_TYPST`).
- Every write bumps `version`, sets `updated_by`, records an event row; conflicts go through `craft_host::conflict`.
- Bus off (no `Ctx.bus`) is not an error: results carry `"bus": "off"`.
- Lints: unwrap/expect/panic denied outside `#[allow]`ed test modules.

## Payload contracts (Tier 4b implements the receivers)

- `deal.won` -> gaincraft: `{deal_id, title, org, org_domain?, contact_name?, contact_email?, value_cents, currency, recurring_months?, closed_on, owner?}`
- `contract.requested` -> contractcraft: `{deal_id, title, counterparty, counterparty_email?, value_cents, currency, term_months?, quote_number?}`
- `quote.accepted` -> billcraft: `{quote_number, revision, deal_id, customer, customer_email?, currency, discount_bp, lines:[{description, qty_milli, unit_cents, vat_pct}], net_cents, vat_cents, gross_cents}`
- `task.requested` -> taskcraft (existing receiver): `{title, description, due_date?, labels:["dealcraft","deal-<id>"]}`; only for task activities on deals whose pipeline has `send_tasks = 1`.
- inbound `form.submitted` (formcraft): flat `{form?, name?, email?, company?, phone?, message?, consent?}` or the same keys under `fields`; becomes a lead, source `web form <form>`, lawful basis `consent` when `consent == true`.
- inbound `renewal.due` / `expansion.requested` (gaincraft): `{account, value_cents?, due?, note?, contract_id?}`; becomes an open deal in the default pipeline's first stage titled `Renewal: <account>` / `Expansion: <account>`, org matched by name (case-insensitive) or created.
- Every inbound event id is recorded in `bus_seen` in the same savepoint as its write; a seen id is acked without a second write.

## Review Focus

1. Re-delivered bus event after a crash before ack: no duplicate lead/deal (bus_seen).
2. Accepting an expired quote (sent, valid_until < today): refused with a clear message.
3. .eml with no matching contact, or a malformed file: counted as unmatched/failed, never aborts the batch.
4. Erasing a contact removes its mail_log rows (addresses are personal data).
5. Quote line edits on a non-draft quote: refused (revise instead).

---

### Task 1: Schema v2 and quotes in the store

**Files:** Create `crates/dealcraft-store/src/quotes.rs`, `crates/dealcraft-store/tests/quotes.rs`; modify `schema.rs` (add `SCHEMA_V2` const), `migrate.rs` (MIGRATIONS gets version 2), `lib.rs` (SCHEMA_VERSION = 2, exports).

**Interfaces (Produces):**
- `QuoteStatus { Draft, Sent, Accepted, Rejected, Expired, Superseded }` (Expired is computed for reads: status sent and valid_until < today; never stored).
- `Quote { id, deal_id, number: String, revision: i64, status: QuoteStatus, valid_until: Option<NaiveDate>, discount_bp: i64, currency, notes, lines: Vec<QuoteLine>, totals: QuoteTotals, sent_on, decided_on, version, updated_by }`
- `QuoteLine { id, position, description, qty_milli, unit_cents, vat_pct }`; `NewQuoteLine { description, qty_milli, unit_cents, vat_pct }`
- `QuoteTotals { net_cents, discount_cents, vat_cents, gross_cents, by_rate: Vec<(i64 vat_pct, i64 net_after_discount, i64 vat)> }`
- `Crm::quote_create(deal_id, valid_until: Option<NaiveDate>, actor) -> Quote` (number `Q-<year>-<NNN>` counted per year, revision 1, currency from deal)
- `quote_get(id, today) -> Quote`, `quote_list(deal_id: Option<i64>, today) -> Vec<Quote>`
- `quote_line_add(id, NewQuoteLine, expected_version, actor)`, `quote_line_remove(id, line_id, expected_version, actor)`, `quote_set(id, discount_bp: Option<i64>, valid_until: Option<Option<NaiveDate>>, notes: Option<String>, expected_version, actor)`
- `quote_send(id, today, expected_version, actor)` (draft -> sent; needs at least one line and a valid_until >= today)
- `quote_decide(id, accepted: bool, today, expected_version, actor)` (sent -> accepted/rejected; expired refused)
- `quote_revise(id, actor) -> Quote` (copy as revision+1 draft with same number; old one superseded; allowed from sent/rejected/expired)
- `quote_totals(lines, discount_bp) -> QuoteTotals` (pure)

- [ ] Write failing tests in `tests/quotes.rs`: `totals_round_per_rate_group` (lines 2 x 1.500,00 @20 and 1 x 99,90 @10, discount 500 bp: net 3099.90 -> discount 155.00 rounded half-up proportionally per rate, vat per group, gross = net - discount + vat), `numbers_count_per_year` (Q-2026-001, Q-2026-002), `send_needs_lines_and_validity`, `lines_locked_after_send`, `expired_is_computed_and_refused_on_accept`, `revise_supersedes_and_keeps_number`, `migration_v1_to_v2_keeps_data` (open a v1 file built with SCHEMA_V1 only, reopen, schema_version == 2 and backup exists).
- [ ] Run `cargo test -p dealcraft-store --test quotes`; expect compile failure (no quotes module).
- [ ] Implement SCHEMA_V2 (quotes, quote_lines, mail_log, bus_seen, ALTER pipelines ADD send_tasks) and quotes.rs. Discount allocation: per rate group `round_half_up(group_net * discount_bp / 10000)`; vat per group `round_half_up(net_after * pct / 100)`.
- [ ] `cargo test -p dealcraft-store` all green; `cargo clippy -p dealcraft-store --all-targets -- -D warnings` clean.
- [ ] Commit `feat(store): schema v2 and quotes with AT VAT, discount and revisions`.

### Task 2: mail log, pipeline task flag, GDPR

**Files:** Create `crates/dealcraft-store/src/mail.rs`, `crates/dealcraft-store/tests/mail.rs`; modify `pipeline.rs`, `gdpr.rs`, `lib.rs`.

**Interfaces (Produces):**
- `MailIn { message_id, at: NaiveDateTime-as-String, from: String, to: Vec<String>, subject, path: Option<String> }`
- `MailLogged { Logged { activity_id, contact_id, deal_id: Option<i64> }, Duplicate, Unmatched }`
- `Crm::mail_log(&MailIn, actor) -> MailLogged`: match from/to against contacts by `norm_email`, first contact matched wins (from before to); direction `in` when from matched else `out`; creates a done `email` activity (subject, contact, contact's org, contact's most recently updated open deal) and a `mail_log` row; duplicate message_id -> Duplicate.
- `Crm::mail_list(contact_id: Option<i64>, deal_id: Option<i64>) -> Vec<MailRow>`
- `Crm::pipeline_set_send_tasks(id, on: bool, actor)`; `Pipeline.send_tasks: bool`.
- `Crm::bus_seen(event_id) -> bool`, `Crm::mark_bus_seen(event_id)` (used inside the caller's savepoint).
- GDPR: export_contact includes `mail`; erase_contact deletes its mail_log rows and reports `mail_deleted`.

- [ ] Failing tests: `logs_inbound_to_contact_and_open_deal`, `duplicate_message_id`, `unmatched_address`, `outbound_when_sender_unknown`, `erase_contact_deletes_mail_log`, `send_tasks_flag_roundtrip`.
- [ ] Run, see failures; implement; `cargo test -p dealcraft-store` green; clippy clean.
- [ ] Commit `feat(store): mail log, send_tasks flag, bus_seen, GDPR covers mail`.

### Task 3: quote tools and Typst PDF in core

**Files:** Create `crates/dealcraft-core/src/quote_doc.rs`, `crates/dealcraft-core/tests/quotes.rs`; modify `lib.rs`, `tools.rs`, `docs/TOOLS.md` (regenerate).

**Interfaces (Produces):** tools `deal_quote_list` (ro, `deal_id?`), `deal_quote_show` (ro, `id`), `deal_quote_create` (`deal_id`, `valid_until?`), `deal_quote_line_add` (`id`, `description`, `qty` string "2" or "1,5", `unit_price` DE money, `vat` 0/10/13/20 default 20, `version`), `deal_quote_line_remove` (`id`, `line_id`, `version`), `deal_quote_update` (`id`, `discount_pct?` "5" or "2,5", `valid_until?`, `notes?`, `version`), `deal_quote_send`, `deal_quote_accept`, `deal_quote_reject` (`id`, `version`), `deal_quote_revise` (`id`), `deal_quote_render` (`id`, `out_dir`, `format` "typ"|"pdf", default pdf). `quote_doc::to_typst(&Quote, seller: &str, customer: &str) -> String`, `quote_doc::typst_bin()` reads `DEALCRAFT_TYPST`.

- [ ] Failing tests: `quote_flow_through_tools` (create, two lines, discount, send, accept -> status accepted, totals in result), `render_typ_escapes_and_lists_lines` (`#`, `*`, `$` in descriptions escaped; DE money in output), `render_pdf_missing_typst_is_clear` (DEALCRAFT_TYPST pointing at a missing exe -> error containing "Typst CLI"), `qty_parse` ("1,5" -> 1500).
- [ ] Implement; seller name from meta key `company_name` (tool `deal_company_set`? no: use `deal_settings_set` already? if absent, seller = "dealcraft"). Ruling allowed: add `deal_company_set` (`name`, `address?`, `vat_id?`) stored in meta, if no existing settings tool exists.
- [ ] Regenerate TOOLS.md via the existing docs_in_sync test pattern; `cargo test -p dealcraft-core` green; clippy clean.
- [ ] Commit `feat(core): quote tools and Typst quote PDF`.

### Task 4: mail ingest and drafts in core

**Files:** Create `crates/dealcraft-core/src/mail.rs`, `crates/dealcraft-core/tests/mail.rs`, `crates/dealcraft-core/tests/fixtures/*.eml`; modify `Cargo.toml` (mail-parser = "1", mail-builder = "2"), `lib.rs`, `tools.rs`.

**Interfaces (Produces):** tools `deal_mail_ingest` (`path`: .eml file, or a maildir root scanning `cur` and `new`, or a plain folder of .eml files) -> `{logged, duplicates, unmatched, failed: [{file, error}]}`; `deal_mail_list` (ro, `contact_id?`, `deal_id?`); `deal_mail_draft` (`contact_id`, `subject`, `body`, `out_dir`, `attach?` path) -> `{path}`; `deal_quote_mail_draft` (`id`, `out_dir`, `attach?`) using the deal contact's email, German subject `Angebot <number>` and a short body.

- [ ] Failing tests: `ingest_folder_counts` (one matching, one duplicate copy, one unmatched, one garbage file -> failed 1), `ingest_maildir_cur_and_new`, `draft_writes_parseable_eml` (parse the written file back with mail-parser: To, Subject, attachment name), `draft_needs_contact_email`.
- [ ] Implement; Message-ID missing -> synthesized `sha256-like` stable id from from+date+subject (use std hash of the bytes, hex) so duplicates still dedupe.
- [ ] Tests green, clippy clean, commit `feat(core): .eml and maildir ingest, .eml drafts`.

### Task 5: bus emit and drain in core

**Files:** Create `crates/dealcraft-core/src/bus.rs`, `crates/dealcraft-core/tests/bus.rs`; modify `lib.rs` (Ctx gets `pub bus: Option<craft_biz::Bus>` and `Ctx::new(crm, actor)`), every `Ctx {` construction site (host.rs, mcp main.rs, app lib.rs/tests.rs), `tools.rs`.

**Interfaces (Produces):** emits after successful writes in `deal_win` (deal.won), `deal_quote_accept` (quote.accepted), new tool `deal_contract_request` (`id` deal, `term_months?`, `quote_id?`) (contract.requested), `deal_activity_add` with kind task on an opted-in pipeline (task.requested). Results gain `"bus": {"<target>": "<event id>"}` or `"off"` or `{"error": ...}` (write is never rolled back for a bus failure). Tools `deal_inbox_drain` -> `{applied:[{event, kind, result}], rejected:[{event, kind, error}]}`, `deal_bus_outgoing` (ro, `limit?`), `deal_pipeline_send_tasks` (`id`, `on`). Host and CLI construct `Bus::new(Bus::default_root())` unless `DEALCRAFT_BUS=off`.

- [ ] Failing tests with a temp bus root: `win_emits_deal_won_to_gaincraft`, `accept_emits_quote_accepted_to_billcraft` (payload lines and totals), `contract_request_emits`, `task_requested_only_when_pipeline_opted_in`, `bus_off_is_not_an_error`, `drain_form_submitted_makes_lead` (flat and `fields` forms, consent), `drain_renewal_makes_deal_and_org`, `drain_redelivery_is_deduped` (emit same event file twice via copying, second is acked without a new lead), `drain_unknown_kind_rejected`.
- [ ] Implement; tests green across workspace, clippy clean; commit `feat(core): craft bus hand-over and inbox drain`.

### Task 6: CLI, window and docs

**Files:** modify `crates/dealcraft-mcp/src/main.rs` (verbs `quotes`, `quote`, `quote-add`, `quote-line`, `quote-send`, `quote-accept`, `quote-pdf`, `mail-ingest`, `inbox`), `crates/dealcraft-app/src/lib.rs` + new `views/quotes.rs` (Quotes view: list per deal, detail with lines table, actions Add line form, Send, Accept, Reject, Revise, Render PDF, Mail draft; deal detail shows quotes and logged mail; Settings gets company fields and per-pipeline "send tasks to taskcraft" toggle; header action "Check inbox" runs drain), COVERAGE entries for every new tool, tests; README/HELP/PRD/CHANGELOG/CHANGELOG_LATEST/TOOLS.md.

- [ ] Failing tests: CLI `quote_cli_roundtrip` (create, add line, send, show JSON), app `quotes_view_lists_and_accepts`, `coverage_complete` (existing check fails once new tools exist without entries).
- [ ] Implement; full `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`; screenshot of the Quotes view via the existing kittest snapshot helper if present.
- [ ] Commit `feat: quotes view, mail and inbox in window and CLI; docs`.
