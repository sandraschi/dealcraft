# DealCraft Help

## Get Started

DealCraft is a sales CRM for a small team (2-10 people): leads, organizations, contact people,
deals in pipelines, activities and follow-ups. It never sends mail or messages by itself.

### First steps

1. **Start the window** (`dealcraft-app`, or `start.bat`).
2. **Load demo data** into the empty database (Commands, then Load demo data, or
   `dealcraft demo-seed`).
3. **Open My work**: your overdue, today and next-7-days activities, open deals and new leads.
4. **Drag a deal card** on the Pipeline to another stage, and plan its next activity.
5. **Add a lead and convert it** to a deal once it is qualified.

## Functions

- **Leads**: capture, round-robin owner, qualify, disqualify, convert to a deal.
- **Organizations and contact people**, with lawful basis and source for each contact.
- **Pipelines and stages** with probabilities; EUR totals and weighted totals.
- **Deals**: move, win, lose with a reason, reopen.
- **Activities**: calls, meetings, notes, due dates, overdue lists.
- **Quotes** with lines, discount and VAT, revisions, PDF (needs Typst).
- **Mail logging** from `.eml` files and maildirs, and `.eml` drafts.
- **Team host**: one database shared by the team, with roles and tokens.
- **GDPR**: export and erase a contact or lead.

## Usage (GUI, CLI & MCP)

### In the window

Pipeline, My work, Deals, Leads, Quotes, Contacts, Organizations, Activities and Settings.
Click a row for the detail panel. Ctrl+K shows every tool as a form. "The window" below has the
details.

### CLI

```powershell
dealcraft my
dealcraft board
dealcraft lead-add "Inbound: pricing question" --person "Joe Mocky" --org "Mocky AG"
```

Every MCP tool also runs as `dealcraft call <tool> --args '<json>'`.

### MCP

`dealcraft mcp` serves tools such as `deal_my_work`, `deal_lead_add`, `deal_move`,
`deal_quote_create` and `deal_gdpr_export` (full list in `docs/TOOLS.md`). With `--server` they
work against the team host.

## Tips & Tricks

- Start the day with `dealcraft my` (or My work).
- "No next step" marks deals without a planned activity; plan one.
- When someone leaves, `deal_reassign` hands over all their open leads, deals and activities.
- Rename an unused stage rather than delete it.
- Free-mail addresses never decide a lead's organization when you convert it.

## Common Pitfalls & Safety

- **Contacts are personal data (GDPR).** Record the lawful basis; answer access and erasure
  requests with the GDPR tools. Erasure cannot be undone.
- **"Changed by X"** means a teammate saved first; reload and redo your change.
- **When the team host is not reachable**, commands stop with exit code 3 and the window is read
  only; nothing is written locally.
- **The team host binds to localhost, a LAN or a Tailscale address**; public addresses are
  refused. Keep tokens private; each person gets their own.
- **No undo in the window yet.**
- **Per-person reports** built on top of DealCraft may need a Betriebsvereinbarung in Austria
  (see the works council note). Not legal advice.
- **Demo seed** refuses a database that is not empty.

## Planned Extensions

Not built yet, from `docs/PRD.md` (as of 2026-12-13):

- Forecast and reports.
- Importers for Zoho, Pipedrive and HubSpot CSV.
- SMBCraft integration.
- A release with installer and `.mcpb` bundle.
- Undo and a login dialog in the window.

Not planned: marketing automation, telephony, a hosted multi-tenant service.

## Other Crafts

- **GainCraft** receives `deal.won`; it sends `renewal.due` and `expansion.requested` back as
  new deals.
- **BillCraft** receives `quote.accepted` and drafts an invoice.
- **ContractCraft** receives `contract.requested`.
- **TaskCraft** receives `task.requested` for pipelines that send tasks.
- **FormCraft** sends `form.submitted`, which becomes a lead.

## Reference

The guide that follows was the whole of this file before 2026-12-13 and is kept as it was.

# dealcraft help

Everything below works the same through the CLI, the MCP tools (`docs/TOOLS.md`) and, with
`--server`, through the team host. Amounts are German-style strings (`12.500,00`), dates
`DD.MM.YYYY` (ISO `YYYY-MM-DD` works too). Writes need the `version` you last read: if a
teammate changed the record in between, dealcraft refuses with "changed by X" and you reload.

## The window (dealcraft-app)

- **Pipeline:** one column per stage, one card per open deal. Drag a card to move the deal. The
  pills above the board show each stage's EUR total and weighted value; deals in other
  currencies are counted apart. "No next step" marks deals without a planned activity. `+` on a
  column adds a deal in that stage. Several pipelines: pick one in the header.
- **My work:** your overdue, today and next-7-days activities, your open deals and new leads.
- **Deals, Leads, Contacts, Organizations:** tables with search (top bar). Click a row for the
  detail panel on the right: Edit, Won, Lost, Reopen, Commit, Move, + Activity; for leads
  Qualify, Convert to deal, Disqualify; for contacts and leads GDPR export and erase (asks first).
- **Activities:** Overdue, Today, Next 7 days, Later. Tick the box to finish one; "Mine only"
  hides the team's. Click the subject to open the deal, lead, contact or organization.
- **Settings:** team (add, activate, deactivate salespeople, hand over work), pipelines and
  stages, GDPR, demo data (empty database only), the last 100 history entries, the connection.
- **Team host:** start the window with `DEALCRAFT_SERVER=http://<host>:14135` (token from
  `dealcraft login` or `DEALCRAFT_TOKEN`). The status bar shows "Team host ... as <you>"; the
  window refreshes every few seconds when teammates change something. If someone changed a
  record after you opened it, you get "Changed by X" and the window reloads instead of
  overwriting. When the host is not reachable a red banner says so and the window is read only.
- Ctrl+K: every tool as a form. Ctrl+wheel: zoom. View menu: light / dark, language.

## Your morning

```powershell
dealcraft my                       # overdue, today, next 7 days, your open deals, your new leads
dealcraft status                   # whole pipeline: EUR total and weighted, deals without a next step
dealcraft board                    # stages with their deals and totals
```

A deal "without a next activity" has no open activity today or later. An overdue activity does
not count; plan the next step.

## From lead to deal

```powershell
dealcraft lead-add "Inbound: pricing question" --person "Joe Mocky" --org "Mocky AG" --email joe@mocky.example --source website
dealcraft leads --status new
dealcraft call deal_lead_update --args '{"id":1,"version":1,"status":"qualified"}'
dealcraft convert 1 --version 2 --value 8.000,00
```

Converting creates the organization, the contact person and the deal in one step, or reuses
an organization with the same e-mail domain (or name) and a contact with the same e-mail.
Free-mail addresses (gmail, gmx, aon and the like) never decide the organization. A lead that
is not a fit: `call deal_lead_disqualify` with a reason.

Leads without an owner go round robin to the active salespeople (`deal_owner_upsert`,
`deal_owner_active`). When someone leaves: `call deal_reassign --args '{"from":"anna","to":"joe"}'`
hands over all open leads, open deals and open activities.

## Working a deal

```powershell
dealcraft deal 7                                  # everything about deal 7, with its version
dealcraft activity-add call "Follow up on proposal" --deal 7 --due 05.12.2026 --time 10:30
dealcraft move 7 4 --version 2                    # to stage 4
dealcraft win 7 --version 3
dealcraft lose 7 --reason "went with competitor" --version 3
dealcraft call deal_reopen --args '{"id":7,"version":4}'
```

Notes (`activity-add note ...`) are logged as done. `done <id> --version V` closes an activity.

## Quotes

```powershell
dealcraft quote-add 7                              # draft for deal 7, valid 30 days
dealcraft quote-line 3 --version 1 "Wartung 2027" --qty 12 --price 950,00
dealcraft quote-line 3 --version 2 "Fachbuch" --price 49,90 --vat 10
dealcraft call deal_quote_update --args '{"id":3,"version":3,"discount_pct":"5"}'
dealcraft quote-pdf 3 --out C:\temp\angebote          # PDF (needs Typst), --typ for the source only
dealcraft quote-send 3 --version 4
dealcraft quote-accept 3 --version 5               # billcraft gets an invoice draft (craft bus)
```

Only drafts change. To change a sent quote, revise it (`deal_quote_revise`): same number, next
revision, the old one is superseded. A sent quote past its validity shows as expired and cannot
be accepted; revise it with a new date. Company name, address, UID and sender e-mail for the PDF
and drafts: Settings > Company details. PDFs need the Typst CLI (`winget install --id
Typst.Typst`, or set `DEALCRAFT_TYPST` to typst.exe).

## Mail

dealcraft never sends mail. `dealcraft mail-ingest <path>` logs an `.eml` file, a folder of
`.eml` files or a maildir (`cur` and `new`): each message whose sender or recipient is a contact
becomes a done e-mail activity on that contact and its open deal; the same Message-ID is logged
once. Drafts (`deal_mail_draft`, `deal_quote_mail_draft`, or the E-mail draft buttons) are `.eml`
files; Outlook opens them as unsent drafts, Thunderbird via "Edit as new".

## Craft bus

| dealcraft sends | to | when |
|---|---|---|
| `deal.won` | gaincraft | a deal is won |
| `quote.accepted` | billcraft | a quote is accepted |
| `contract.requested` | contractcraft | Deal detail > Request contract |
| `task.requested` | taskcraft | a task on a deal whose pipeline sends tasks (Settings > Pipelines) |

dealcraft receives `form.submitted` (formcraft, becomes a lead) and `renewal.due` /
`expansion.requested` (gaincraft, become deals). Settings > Check inbox (or `dealcraft inbox`)
applies them; each event is applied once even if it is delivered twice. `dealcraft outbox` and
Settings > Mail and craft bus show whether the other crafts applied or rejected what was sent.
`DEALCRAFT_BUS=off` turns the bus off; hand-overs then report "off".

## Pipelines and stages

`deal_pipeline_add` with stages and probabilities, `deal_stage_add` / `deal_stage_update` to add,
rename, re-weight or move a stage. A stage can only be deleted while it is empty and no deal has
ever passed through it (its stage history would be lost): rename it instead.

## Money

Totals and weighted totals count EUR deals only. Deals in other currencies are listed and
counted (`other_currency_count`), never converted.

## Team host

1. On the machine that keeps the data: `dealcraft serve` (localhost) or
   `dealcraft serve --bind <LAN or Tailscale address>`. Public and wildcard addresses are refused.
   The first start prints the owner's token once.
2. The owner creates a token per person:
   `dealcraft --server http://<host>:14135 call host_user_create --args '{"name":"anna","role":"member"}'`.
   Roles: owner (everything, user admin, backups), member (read and write), viewer (read only).
   AI agents get their own user with `"agent": true`.
3. Each person once: `dealcraft login --server http://<host>:14135 --token ch_...`
   (stored in Windows Credential Manager). Then add `--server http://<host>:14135` to any command.
4. Owners: `host_backup`, `host_audit_export`, `host_token_rotate`, `host_user_disable`.

If the host is not reachable, commands stop with exit code 3 and nothing is written locally.

## GDPR (DSGVO)

- Record why you may keep a contact: `lawful_basis` = `legitimate_interest` (default), `consent`
  or `contract`, and `source` (where the contact came from).
- Access request (Art. 15): `call deal_gdpr_export --args '{"contact":12}'` (or `"lead"`).
- Erasure (Art. 17): `call deal_gdpr_erase --args '{"contact":12,"confirm":true}'`. Removes the
  person, their own activities and their traces in the history; deals stay with the contact
  link cleared. It cannot be undone.

## Works council note (Austria)

dealcraft shows each salesperson's own pipeline and activities because the work needs them. It
has no activity counts per person, no rankings and no tracking of who opened what. If you build
per-person reports on top of it, a Betriebsvereinbarung (ArbVG section 96a) may be required.
Not legal advice.

## Demo data

`dealcraft demo-seed` fills an empty database with DEMO organizations, contacts, deals,
activities and leads (mock names, `.example` domains). It refuses a database that is not empty.
