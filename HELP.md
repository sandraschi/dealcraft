# dealcraft help

Everything below works the same through the CLI, the MCP tools (`docs/TOOLS.md`) and, with
`--server`, through the team host. Amounts are German-style strings (`12.500,00`), dates
`DD.MM.YYYY` (ISO `YYYY-MM-DD` works too). Writes need the `version` you last read: if a
teammate changed the record in between, dealcraft refuses with "changed by X" and you reload.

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
