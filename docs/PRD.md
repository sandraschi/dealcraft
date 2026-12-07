# dealcraft PRD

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
- CLI (curated verbs plus `call` for all 42 tools) and MCP stdio server; DEMO seed.
- Team mode on craft-host: `serve` (port 14135), `login`, `--server`; roles, tokens, conflicts,
  long-poll change feed, backups, audit export.
- Desktop window `dealcraft-app` on the suite frame: pipeline board with drag to move, my work,
  deals / leads / contacts / organizations with detail panels, activities agenda, settings;
  every tool reachable (coverage test), menu bar and Help suite, light / dark, EN / DE, Ctrl+wheel
  zoom. Works local or on the team host (`DEALCRAFT_SERVER`) with live refresh, "changed by X"
  and a read-only offline banner.

## Boundaries

Not built and not planned: marketing automation (campaigns, newsletters, sequences), telephony
and messaging, website tracking, enrichment from scraped or grey sources, territories and
enterprise forecasting hierarchies, hosted multi-tenant service. dealcraft never sends a message
by itself and keeps no per-person productivity figures.

## Honest gaps (next plans)

- **Window:** built (v0.1.0). No undo yet; no in-window login dialog (team mode is chosen with
  `DEALCRAFT_SERVER` before start).
- **Quotes** with PDF, **mail logging** (`.eml` ingest, reply drafts): not built.
- **Hand-over on won deals** to gaincraft, contractcraft, billcraft, taskcraft over the craft bus,
  and web-to-lead from formcraft: not built.
- **Forecast, reports, importers** (Zoho, Pipedrive, HubSpot CSV): not built.
- **SMBCraft integration**: not built.
- **Release** (installer, mcpb bundle): not built.
- Data is synthetic only; nobody has run a real pipeline on it yet.
