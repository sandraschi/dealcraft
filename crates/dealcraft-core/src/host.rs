//! dealcraft behind a craft-host team server.

use crate::{call_tool, is_read_only, tools, Ctx, APP, VERSION};
use dealcraft_store::Crm;
use serde_json::Value;
use std::path::Path;

pub struct DealHost {
    pub ctx: Ctx,
}

impl DealHost {
    /// In-memory database, for `serve --smoke` and tests.
    pub fn new_memory() -> Result<DealHost, String> {
        Ok(DealHost {
            ctx: Ctx {
                crm: Crm::open_memory().map_err(|e| e.to_string())?,
                actor: "system".into(),
                today: None,
            },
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
