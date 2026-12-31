# Changelog

## 0.1.2 - 2026-12-31

- Fixed: The programs start on a Windows without the Visual C++ runtime. Before, they needed `VCRUNTIME140.dll` and did not start on a fresh Windows.
- Fixed: No black console window beside the app, and none flashes up when it makes a PDF.
- Shared window library updated to craft-biz v0.3.13: clickable groups in the side bar, warning and error text that is readable on every skin, and AI keys kept in the system credential store instead of a plain text file.

## 0.1.1 - 2026-12-22

- GDPR erase matches whole addresses and names, not parts of them, so it no longer touches other people's records.
- Window: eleven skins, and a tabbed Help Center with readable tables and links (craft-biz v0.3.7).
- Installer: asks you to close a running app before installing or uninstalling.

## 0.1.0 - 2026-12-12 (pre-release)

Published as a GitHub pre-release: the README has no checked feature matrix yet (see
`docs/gaps.md`). Windows binaries only.

- Builds from a fresh clone (2026-12-12): craft-biz, craft-host and craft-biz-ui come from
  `github.com/sandraschi/craft-biz` at tag `v0.2.0` instead of a `../craft-biz` path.
- Licence files (`LICENSE-MIT`, `LICENSE-APACHE`, `NOTICE`, `ATTRIBUTION.md`), CI on Linux,
  Windows and macOS, and the fleet craft scaffold: `start.ps1`, `scripts/release.ps1`, the
  per-user installer script, `xtask` gates and `deny.toml`.
- `serde_json` 1.0.157 in the lock (RUSTSEC-2026-0649, RUSTSEC-2026-0650).

- Quotes, mail and craft bus (schema v2, migrated with a backup of the old file): quotes with
  AT VAT, discount, validity, revisions and a Typst PDF; company details; `.eml` / maildir mail
  logging and `.eml` drafts; hand-over of won deals (gaincraft), accepted quotes (billcraft),
  contract requests (contractcraft) and deal tasks (taskcraft, per pipeline); inbox for formcraft
  web forms and gaincraft renewals / expansions with exactly-once application; outbox status.
  Window: Quotes page and detail, quotes and e-mails on the deal panel, E-mail draft on contacts,
  Settings > Company / Mail and craft bus / task toggle. CLI: `quotes`, `quote`, `quote-add`,
  `quote-line`, `quote-send`, `quote-accept`, `quote-pdf`, `mail-ingest`, `inbox`, `outbox`.
  63 MCP tools.

- Window `dealcraft-app`: pipeline board (drag to move, EUR totals and weighted per stage,
  "No next step"), my work, deals / leads / contacts / organizations with detail panels, activities
  agenda, settings (team, pipelines and stages, hand-over, GDPR, demo data, history); every tool
  reachable; local or team host (`DEALCRAFT_SERVER`) with live refresh, "Changed by X" and an
  offline read-only banner. `default_db` and `team_token` are shared by CLI and window.

- Repository, workspace (store, core, mcp crates), schema v1 and migration runner.
- Store: owners, organizations, contact people (unique domain / e-mail, automatic linking),
  pipelines with stages and probabilities, deals with stage history and EUR-only board totals,
  leads with round robin, qualify, disqualify and convert (one transaction, reuse of existing
  organizations and contacts, free-mail domains excluded), activities with due filters and the
  "no next activity" rule, bulk reassignment, GDPR export and erase with history scrubbing.
  Optimistic versions everywhere; one history row per write.
- Core: 42 MCP tools (16 read-only), `call_tool`, DEMO seed.
- Binary `dealcraft`: CLI verbs, `call` for every tool, MCP stdio server, generated docs/TOOLS.md.
- Team mode on craft-host: `dealcraft serve` (port 14135), `login`, `--server`, roles and
  tokens, "changed by X" conflicts, exit codes 3 (host not reachable) and 4 (conflict).
