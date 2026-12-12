# dealcraft

![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)
![Rust](https://img.shields.io/badge/rust-2021-orange?logo=rust)
![MCP stdio](https://img.shields.io/badge/MCP-stdio-purple)

Sales CRM for a small team (2-10 people): leads, organizations, contact people, deal
pipelines with stages, activities and follow-ups, owners and round-robin assignment.
One SQLite file, one binary that is both CLI and MCP server, shared by the team through a
craft-host server. Part of the back-office craft suite; replaces Zoho CRM, Pipedrive and
HubSpot Sales for the small case. After the sale, gaincraft (customer success),
contractcraft and billcraft take over (hand-over over the craft bus is planned, not built).

![DealCraft pipeline board (demo data)](docs/screenshot.png)

Status: **v0.1.0, data + CLI + MCP + team host + desktop window, tested.** Quotes, mail
logging, the hand-over to the other crafts, forecast and reports, importers and the SMBCraft
integration are planned (see [docs/PRD.md](docs/PRD.md)). Synthetic demo data only.

- How to use it day to day: [HELP.md](HELP.md)
- What it is for and where it stops: [docs/PRD.md](docs/PRD.md)
- Every MCP tool: [docs/TOOLS.md](docs/TOOLS.md) (generated, checked by a test)
- Changes: [CHANGELOG.md](CHANGELOG.md)

## What it does

- **Leads:** capture, qualify, disqualify with a reason, convert into organization + contact
  person + deal in one step. Existing organizations (by e-mail domain or name) and contacts
  (by e-mail) are reused; free-mail domains (gmail, gmx, aon, ...) are never treated as a company.
- **Organizations and contact people:** business data only, unique domain and e-mail, a contact
  is linked to the organization with its e-mail domain automatically.
- **Deals:** several pipelines with ordered stages and a win probability each; value in cents
  and a currency, expected close, owner, commit flag, recurring months. Won / lost (with
  reason) / reopen; stage history for cycle times.
- **Board:** open deals per stage with EUR total and weighted value. Other currencies are shown
  and counted separately, never converted.
- **Activities:** call, meeting, task, e-mail, note; due date and time; overdue / today / week
  views; deals without a next activity are flagged.
- **Owners:** every lead, deal and activity has a salesperson; new leads without an owner go
  round robin to the active salespeople; hand everything open from one person to another.
- **GDPR:** export everything about a contact or lead (Art. 15), erase it (Art. 17) including
  its traces in the history. Every contact and lead records its source and lawful basis.
- **Team host:** `dealcraft serve` runs a craft-host server (port 14135) that owns the
  database; teammates use `--server`. Roles owner / member / viewer, per-user tokens,
  "changed by X" instead of silently overwriting someone's edit.
- **Quotes:** lines with Austrian VAT (0, 10, 13, 20 %), discount, validity, numbers
  `Q-2026-001`, revisions; sent / accepted / rejected / expired; PDF through the Typst CLI.
- **Mail logging:** point it at `.eml` files, a folder or a maildir; messages are matched to
  contacts by address and logged on their open deal. Drafts (`.eml`) to a contact or with a quote
  attached open in your mail program for you to send.
- **Craft bus:** a won deal goes to gaincraft, an accepted quote to billcraft, a contract request
  to contractcraft, deal tasks to taskcraft (per pipeline); formcraft web forms arrive as leads,
  gaincraft renewals and expansions as deals. `DEALCRAFT_BUS=off` turns it off.
- **Never sends anything.** No mail, no messages, no tracking of who opened what.

## The window

`dealcraft-app` is the desktop window in the Pipedrive / Zoho layout: **Pipeline** board (drag
deals between stages, EUR totals and weighted values per stage, "No next step" badges),
**My work**, **Deals**, **Leads**, **Quotes**, **Contacts**, **Organizations** (tables with a detail panel
for every record: edit, won / lost / reopen, convert, GDPR export / erase), **Activities**
(overdue / today / next 7 days, tick to finish) and **Settings** (team, pipelines and stages,
hand-over, GDPR, history). Ctrl+K opens every tool as a form, Ctrl+wheel zooms, light and dark,
English and German. With `DEALCRAFT_SERVER=http://<host>:14135` it works on the team host
instead of the local file, refreshes when teammates change something and turns read-only with a
banner when the host is not reachable.

```powershell
cargo run --release -p dealcraft-app -- --demo     # window with DEMO data
```

![Quotes page with a quote's lines and totals](docs/screenshot-quotes.png)

## Quick start

```powershell
cargo build --release
.\target\release\dealcraft demo-seed      # DEMO data in %LOCALAPPDATA%\dealcraft\dealcraft.db
.\target\release\dealcraft board
.\target\release\dealcraft my
```

## Team mode

```powershell
# On the machine that keeps the data (prints the first owner's token once):
dealcraft serve                           # localhost only
dealcraft serve --bind 100.101.102.103    # a Tailscale or LAN address; public addresses are refused
# The owner creates a token per teammate:
dealcraft --server http://<host>:14135 call host_user_create --args '{"name":"anna","role":"member"}'
# Each teammate, once:
dealcraft login --server http://<host>:14135 --token ch_...
dealcraft --server http://<host>:14135 my
```

## MCP

```json
{ "mcpServers": { "dealcraft": { "command": "dealcraft", "args": ["mcp"] } } }
```

Add `"--server", "http://<host>:14135"` before `"mcp"` to work on the team's data.

## Build and test

```powershell
just check; just test; just fmt-check   # clippy -D warnings, all tests, rustfmt
just docs                               # regenerate docs/TOOLS.md
```

dealcraft takes craft-biz (shared kernel), craft-host and craft-biz-ui from
`github.com/sandraschi/craft-biz` at a pinned tag (`v0.2.0`, see the workspace `Cargo.toml`), so
it builds from a fresh clone with no sibling checkout. Until 2026-12-12 this was a `../craft-biz`
relative path.

`cargo run -p xtask -- ci` runs the full gate list (fmt, clippy, tests, assets, layers, wasm,
deny). `deny` needs `cargo-deny` installed.

## Licence

Dual-licensed under `MIT OR Apache-2.0`. See [LICENSE-MIT](./LICENSE-MIT),
[LICENSE-APACHE](./LICENSE-APACHE), [NOTICE](./NOTICE) and [ATTRIBUTION.md](./ATTRIBUTION.md).
