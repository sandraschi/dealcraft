# DealCraft v0.1.1

**Pre-release**, because the README has no Implemented / Partial / Planned feature matrix yet.

Changes since v0.1.0.

## What is new

- GDPR erase matches whole addresses and names, not parts of them, so it no longer touches other people's records.
- Window: eleven skins, and a tabbed Help Center with readable tables and links (craft-biz v0.3.7).
- Installer: asks you to close a running app before installing or uninstalling.

## Downloads (Windows x64)

- `dealcraft-0.1.1-setup.exe`: installer for your user account, no admin rights needed.
- `dealcraft-app.exe`: the desktop window.
- `dealcraft.exe`: command line and MCP server.
- `dealcraft-0.1.1-windows-x64-portable.zip`: the same programs in one folder.
- `SHA256SUMS.txt`: checksums.

The files are not code-signed. If Windows SmartScreen warns, choose More info > Run anyway.

---

Earlier releases:

# dealcraft 0.1.0

First version: data, CLI, MCP server, team host and the desktop window.

- Window `dealcraft-app`: pipeline board, my work, lists with detail panels, activities, settings;
  local or on the team host with live refresh and an offline banner.

- Leads (round robin, qualify, disqualify, convert), organizations, contact people, pipelines,
  deals, board with EUR totals, activities with overdue / today / week, hand-over of open work.
- GDPR export and erase.
- Quotes with Austrian VAT, discount, validity, revisions and a Typst PDF.
- Mail logging from `.eml` files, folders and maildirs; `.eml` drafts (dealcraft never sends).
- Craft bus: won deals to gaincraft, accepted quotes to billcraft, contract requests to
  contractcraft, deal tasks to taskcraft; web forms (formcraft) and renewals (gaincraft) come in.
- 63 MCP tools; every one is also `dealcraft call <tool>`.
- Team mode: `dealcraft serve`, `dealcraft login`, `--server`.

## About this release (2026-12-12)

- **Pre-release.** The README has no checked feature matrix yet, and the window has only been
  run on Windows. Open items are listed in `docs/gaps.md`.
- Downloads: `dealcraft-0.1.0-setup.exe` (per-user installer, no admin rights),
  `dealcraft-app.exe` (window) and `dealcraft.exe` (CLI and MCP server) as plain executables,
  a portable zip as an extra, and `SHA256SUMS.txt`. The binaries are not code-signed, so
  Windows SmartScreen will warn on first start.
- Builds from a fresh clone: the shared craft-biz crates come from a pinned tag (`v0.2.0`).
- Tested: 136 tests on Windows, Linux and macOS in CI. Synthetic demo data only.
- Known limit: saved team-host tokens work on Windows only; on Linux and macOS set
  `$DEALCRAFT_TOKEN`.
