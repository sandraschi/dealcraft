//! dealcraft behind a craft-host team server.

use crate::{call_tool, is_read_only, tools, Ctx, APP, VERSION};
use dealcraft_store::Crm;
use serde_json::Value;
use std::path::Path;

/// Token for a team host: `$DEALCRAFT_TOKEN` when set, else the one saved by
/// `dealcraft login` in the OS credential store.
pub fn team_token(url: &str) -> Result<String, String> {
    if let Ok(t) = std::env::var("DEALCRAFT_TOKEN") {
        if !t.trim().is_empty() {
            return Ok(t.trim().to_string());
        }
    }
    match craft_host::tokens::load_token(APP, url) {
        Ok(Some(t)) => Ok(t),
        Ok(None) => Err(format!(
            "no token saved for {url}: run `dealcraft login --server {url} --token <token>` (ask the host owner for a token)"
        )),
        Err(e) => Err(format!("cannot read the saved token: {e}")),
    }
}

/// Default database: `$DEALCRAFT_DB`, else `%LOCALAPPDATA%\dealcraft\dealcraft.db`,
/// else `$XDG_DATA_HOME` or `~/.local/share`. Never a machine-specific path.
pub fn default_db() -> std::path::PathBuf {
    use std::path::PathBuf;
    if let Ok(p) = std::env::var("DEALCRAFT_DB") {
        if !p.trim().is_empty() {
            return PathBuf::from(p);
        }
    }
    let base = std::env::var("LOCALAPPDATA")
        .or_else(|_| std::env::var("XDG_DATA_HOME"))
        .map(PathBuf::from)
        .or_else(|_| std::env::var("HOME").map(|h| PathBuf::from(h).join(".local").join("share")))
        .unwrap_or_else(|_| PathBuf::from("."));
    base.join("dealcraft").join("dealcraft.db")
}

pub struct DealHost {
    pub ctx: Ctx,
    /// True when serving a team: tools that read or write files on this
    /// machine are refused (they would act on the host's disk, not the
    /// caller's).
    pub serving: bool,
}

/// Tools that touch the local file system.
pub const FILE_TOOLS: &[&str] = &[
    "deal_quote_render",
    "deal_quote_mail_draft",
    "deal_mail_draft",
    "deal_mail_ingest",
];

impl DealHost {
    /// In-memory database, for `serve --smoke` and tests.
    pub fn new_memory() -> Result<DealHost, String> {
        Ok(DealHost {
            ctx: Ctx {
                crm: Crm::open_memory().map_err(|e| e.to_string())?,
                actor: "system".into(),
                today: None,
                bus: None,
            },
            serving: true,
        })
    }
}

impl craft_host::HostApp for DealHost {
    fn name(&self) -> &str {
        APP
    }

    fn version(&self) -> &str {
        VERSION
    }

    fn tools(&self) -> Vec<Value> {
        tools()
    }

    fn is_read_only(&self, tool: &str) -> bool {
        is_read_only(tool)
    }

    fn call(&mut self, actor: &str, tool: &str, args: &Value) -> Result<Value, String> {
        let name = craft_biz::mcp::normalize_tool_name(tool);
        if self.serving && FILE_TOOLS.contains(&name.as_str()) {
            return Err(format!(
                "{name} reads or writes files, so it only runs on the host machine (dealcraft CLI there), not through the team host"
            ));
        }
        self.ctx.actor = actor.to_string();
        call_tool(&mut self.ctx, tool, args)
    }

    fn events_since(&mut self, since: i64, limit: usize) -> Result<Vec<Value>, String> {
        self.ctx
            .crm
            .events_since(since, limit)
            .map_err(|e| e.to_string())?
            .into_iter()
            .map(|e| serde_json::to_value(e).map_err(|e| e.to_string()))
            .collect()
    }

    fn backup_to(&mut self, dest: &Path) -> Result<(), String> {
        self.ctx.crm.backup_to(dest).map_err(|e| e.to_string())
    }
}
