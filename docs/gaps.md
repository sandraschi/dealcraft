# Gaps

Last reviewed: 2026-12-12.

Dated and specific. An entry leaves this file only when the item is fixed and tested.

## Platform

- **2026-12-12 - Saved team-host tokens work on Windows only.** `dealcraft login` stores the
  token through craft-host, which is wired for the Windows Credential Manager and nothing else.
  On Linux and macOS a `--server` call without `$DEALCRAFT_TOKEN` stops with "token storage is
  only wired for Windows Credential Manager". Setting `$DEALCRAFT_TOKEN` works on every system.
  Found by the first CI run on Linux and macOS (run 48992726877); the test
  `server_without_login_says_so` now asserts the message each system really gives. The fix
  belongs in craft-biz (`craft-host/src/tokens.rs`): a Secret Service and a Keychain backend.
- **2026-12-12 - Linux and macOS are built and tested in CI but nobody has run the window
  there.** The release ships Windows binaries only.

## Release

- **2026-12-12 - No feature matrix in the README yet.** The Status paragraph near the top is
  older than the code: quotes, mail logging and the craft-bus hand-over are listed there as
  planned, while CHANGELOG.md and the SMBCraft integration say they exist. Until the README has a
  checked `Implemented / Partial / Planned` table, releases are marked pre-release
  (CRAFT_FLEET_RULES section 4).
- **2026-12-12 - No screenshots in both themes from the app's own runner.** `docs/screenshot.png`
  is the light theme; there is no dark one.
- **2026-12-12 - No mcpb bundle.** `scripts/craft.config.psd1` has `Mcpb = $false`; the release
  has no `.mcpb` asset.
