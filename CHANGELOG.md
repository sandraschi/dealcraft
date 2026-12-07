# Changelog

## 0.1.0 (unreleased)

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
