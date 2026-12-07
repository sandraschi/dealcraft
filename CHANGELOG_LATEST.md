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
