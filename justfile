set windows-shell := ["powershell.exe", "-NoProfile", "-Command"]

default:
    @just --list

check:
    cargo clippy --workspace --all-targets --all-features -- -D warnings

test:
    cargo test --workspace

fmt-check:
    cargo fmt --all --check

# Regenerate docs/TOOLS.md from the tool catalog (LF, no BOM).
docs:
    $md = cargo run -q -p dealcraft-mcp -- tools --markdown; [IO.File]::WriteAllText((Join-Path (Get-Location) 'docs\TOOLS.md'), (($md -join "`n").TrimEnd() + "`n"), (New-Object Text.UTF8Encoding $false))

run-mcp:
    cargo run -p dealcraft-mcp -- mcp

# Team host on localhost:14135 (craft-host). Add --bind for LAN or Tailscale.
serve:
    cargo run -p dealcraft-mcp -- serve

ci: check test fmt-check
