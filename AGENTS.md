# AGENTS.md - dealcraft

Sales CRM for a small team. Read first:
`mcp-central-docs/standards/RUST_ARTCRAFT_STANDARD.md`,
`mcp-central-docs/projects/craft-fleet-expansion/specs/2026-12-03-dealcraft-and-craft-host-design.md`,
then `docs/PRD.md` here. Build plans: `docs/superpowers/plans/`.

## Layout

- `crates/dealcraft-store` (L1): SQLite WAL store. Owners, organizations, contacts, leads, pipelines, stages, deals, stage history, activities, events. Migration runner in `migrate.rs`; `schema.rs` is v1 and is never edited after release.
- `crates/dealcraft-core` (L1): tool catalog with read-only flags, `call_tool`, `DealHost` (craft-host adapter), demo seed.
- `crates/dealcraft-mcp` (L2): `dealcraft` binary. CLI verbs map onto the same tool calls as MCP; `serve` runs the team host, `--server` makes every verb go through it.
- `crates/dealcraft-app` (L3): `dealcraft-app` window on `craft-biz-ui::app::Shell`. Reads and writes only through a `CommandSink` (local `DealHost` or `RemoteSink` with `DEALCRAFT_SERVER`); every click becomes an `Action` built by a tested `DealApp` method. `COVERAGE` maps every tool to its place (test). High contrast: craft-biz-ui theme tokens only, no custom greys; Ctrl+wheel zoom comes from the shell.
- Shared kernel: `../craft-biz` (money, MCP loop, confinement) and `../craft-biz/crates/craft-host` (team host). Path dependencies are relative; never hardcode machine paths (no drive letters, no `D:\Dev\repos`) in code or shipped docs.

## Invariants (never weaken)

- Every write appends one `events` row in the same transaction.
- Every editable row has `version` and `updated_by`; stale writes fail with `CrmError::Conflict`, which core turns into `craft_host::conflict` (HTTP 409, "changed by X").
- Contact data is business data only. `lawful_basis` and `source` on every contact and lead. GDPR export and erase scrub history payloads.
- No outbound messages of any kind. No per-person activity counts or rankings (ArbVG section 96a, works councils).
- Money is i64 cents, DE strings in and out; totals count EUR only and never convert currencies.
- Owner handle = actor without `user:` / `agent:`.
- Demo data only via `deal_demo_seed`, only on an empty database, mock names, `.example` domains.

## Docs (keep current in the same commit)

- `README.md`, `HELP.md`, `docs/PRD.md` (disclaimer stays at the top), `docs/TOOLS.md` (generated: `just docs`; a test fails when stale), `CHANGELOG.md`, `CHANGELOG_LATEST.md`.

## Repo hygiene

- Line endings: LF only (`.gitattributes`). CRLF breaks commit hooks.
- Single trunk `main`. No agent branches, no leftover WIP branches.
- No em dash characters anywhere (code, docs, commit messages). Use a hyphen.
- No `*.bak`, `*.db`, `target/`, binaries in git.

## Gates

1. `cargo clippy --workspace --all-targets --all-features -- -D warnings`
2. `cargo test --workspace` (includes the docs/TOOLS.md sync test and the MCP probe)
3. `cargo fmt --all --check`
4. `Cargo.lock` committed, clean `git status`
5. `CHANGELOG.md` entry; README / HELP / PRD updated if behaviour changed

## Documentation preservation and hooks

On 2026-11-20 a README "standardization" sweep across the fleet deleted project descriptions,
status sections and user warnings in nine repos. Full rules:
`mcp-central-docs/standards/CONTENT_PRESERVATION_STANDARD.md`.

- Applying any standard or template restructures; it never deletes. Move content (within the file
  or to `docs/` with a link), do not drop it. Never remove what the project is, what it is based on,
  its status (what works, what does not, what is not built) or warnings to users.
- Remove content only when Sandra explicitly asks for that removal, in this repo.
- Never add claims you have not verified (release downloads, versions, test counts, features).
- Only standards with `status: active` may be applied across repos. A change across several repos is
  done on one repo first and approved by Sandra; its commits name the tool and carry a `Sweep-Id:` line.
- `.githooks/commit-msg` blocks a commit that deletes a Markdown file, removes 20% of its lines
  (15 or more) or removes 3 or more headings. A removal Sandra asked for passes with
  `Docs-Removal-Approved: <who and why>` in the message. Enable once per clone:
  `git config core.hooksPath .githooks`. Never use `--no-verify`; if a hook blocks you, stop and ask.
