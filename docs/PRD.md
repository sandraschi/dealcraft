# dealcraft PRD

## Part 1: What DealCraft Is (For Founders & Friends)

When you are growing a small business, your sales pipeline usually starts in your head and quickly turns into sticky notes and forgotten follow-ups. Enterprise customer-relationship platforms are built for hundred-person sales floors, not a founder trying to keep ten warm conversations moving.

**DealCraft** is a clean, local-first sales pipeline and contact manager for small teams. It tracks legitimate business contacts, active opportunities, deal stages, expected values, and next follow-up steps — all stored privately on your own machine. When a deal is won, it hands the customer and project straight over to your contracting, invoicing, and customer-health apps.

**What DealCraft deliberately does not do:** It never sends emails or messages by itself, never scrapes or buys contact lists, and keeps you fully in charge of European privacy compliance (General Data Protection Regulation) for the contacts you choose to store.

---

## Part 2: Engineering & Acceptance Specification

> **Disclaimer.** dealcraft is a sales CRM for legitimate business contacts. It is not a tool
> for piracy, DRM breaking, scraping or buying contact data from grey or black sources,
> torrenting, or spam. It never sends mail or messages by itself. Contact data you store is
> personal data under the GDPR (DSGVO): you are responsible for having a lawful basis, and
> dealcraft gives you the export and erase tools to honour Art. 15 and Art. 17 requests.
> Not legal advice.

## What it is

A sales CRM for a small team (2-10 people): leads, organizations, contact people, deals in
pipelines with stages, activities and follow-ups, owners and assignment, shared by the team
through one host. Local-first, one SQLite file, one binary that is CLI and MCP server.
Part of the back-office craft suite; replaces Zoho CRM, Pipedrive and HubSpot Sales for
the small case. Design: `mcp-central-docs/projects/craft-fleet-expansion/specs/2026-12-03-dealcraft-and-craft-host-design.md`.

## Users

- A small sales team (2-10 people) and its manager, on several machines, sharing one host.
- An agent (via MCP, with its own token in team mode) that captures leads, plans follow-ups and
  answers "what is in my pipeline".

## Jobs

1. Never lose a lead: capture it, give it an owner (round robin), qualify or disqualify it.
2. Turn a good lead into a deal without retyping the company and the person.
3. See the pipeline per stage with honest totals, and every deal's next step.
4. Plan and log calls, meetings, tasks and notes; see what is overdue today.
5. Work as a team on the same data without overwriting each other.
6. Answer GDPR access and erasure requests in minutes.

## Today (v0.1.0)

- Leads with round-robin assignment, qualify, disqualify, convert (reusing organizations by
  domain or name and contacts by e-mail, free-mail domains excluded), all in one transaction.
- Organizations and business contact people with unique domain / e-mail and automatic linking.
- Pipelines with ordered stages and probabilities; deals with value and currency, owner,
  expected close, commit flag, recurring months; won, lost with reason, reopen; stage history.
- Board with EUR total and weighted value per stage; other currencies counted, not converted.
- Activities with due date and time; overdue / today / week; "no next activity" rule.
- Bulk hand-over of open work between salespeople.
- GDPR export and erase, history scrubbed on erase; source and lawful basis per person.
- Optimistic versions on every record; history (event) row for every write.
- CLI (curated verbs plus `call` for all 63 tools) and MCP stdio server; DEMO seed.
- Team mode on craft-host: `serve` (port 14135), `login`, `--server`; roles, tokens, conflicts,
  long-poll change feed, backups, audit export.
- Desktop window `dealcraft-app` on the suite frame: pipeline board with drag to move, my work,
  deals / leads / contacts / organizations with detail panels, activities agenda, settings;
  every tool reachable (coverage test), menu bar and Help suite, light / dark, EN / DE, Ctrl+wheel
  zoom. Works local or on the team host (`DEALCRAFT_SERVER`) with live refresh, "changed by X"
  and a read-only offline banner.
- Quotes (schema v2): lines with quantity, net unit price and Austrian VAT (0, 10, 13, 20 %),
  discount, validity (30 days by default), numbers `Q-<year>-<NNN>`, revisions, draft / sent /
  accepted / rejected / expired (computed) / superseded; totals per VAT rate, half-up rounding.
  Typst source and PDF through the Typst CLI (no fake PDF without it); company details printed.
- Mail: `.eml` files, folders and maildirs are logged against contacts by address as done e-mail
  activities on the contact's open deal, de-duplicated by Message-ID; `.eml` drafts to a contact
  or offering a quote (PDF attached), opened as unsent drafts in Outlook. Nothing is sent.
- Craft bus: deal won to gaincraft, accepted quote to billcraft, contract request to
  contractcraft, deal tasks to taskcraft (opt-in per pipeline); inbox turns formcraft web forms
  into leads and gaincraft renewals / expansions into deals, each event applied once. Outbox
  shows what the other crafts did with every hand-over.

## Boundaries

Not built and not planned: marketing automation (campaigns, newsletters, sequences), telephony
and messaging, website tracking, enrichment from scraped or grey sources, territories and
enterprise forecasting hierarchies, hosted multi-tenant service. dealcraft never sends a message
by itself and keeps no per-person productivity figures.

## Honest gaps (next plans)

- **Window:** built (v0.1.0). No undo yet; no in-window login dialog (team mode is chosen with
  `DEALCRAFT_SERVER` before start).
- **Quotes, mail, bus:** built (v0.1.0) on both sides: gaincraft takes `deal.won` (account, ARR)
  and sends `renewal.due` / `expansion.requested`; contractcraft drafts a contract from
  `contract.requested`; billcraft drafts an invoice from `quote.accepted`; formcraft sends
  `form.submitted` (`form_route_leads`). Checked end to end on one machine with a shared bus
  folder. A deal that has both an accepted quote and a signed contract can be invoiced twice
  (quote by billcraft, contract by contractcraft's `contract.signed`); pick one path per deal.
  The quote PDF has only been tested as Typst source here (no Typst CLI on the build machine).
  In team mode the host refuses PDF, draft and mail-ingest tools (they would act on the host's
  disk); run them with the CLI on the host machine. Rendering in the teammate's own window is a
  later step.
- **Forecast, reports, importers** (Zoho, Pipedrive, HubSpot CSV): not built.
- **SMBCraft integration**: not built.
- **Release** (installer, mcpb bundle): not built.
- Data is synthetic only; nobody has run a real pipeline on it yet.
