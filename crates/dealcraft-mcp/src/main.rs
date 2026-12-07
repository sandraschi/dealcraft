//! `dealcraft`: CLI and MCP stdio server in one binary.
//!
//! Every CLI verb builds the same tool-argument JSON an MCP client would send
//! and goes through `call_tool`, so CLI and MCP share one code path. In `mcp`
//! mode stdout carries only JSON-RPC; logs go to stderr.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use clap::{Parser, Subcommand};
use craft_biz::mcp::{serve_stdio, tools_markdown, ToolHost};
use dealcraft_core::{call_tool, tools, Ctx, APP, VERSION};
use dealcraft_store::Crm;
use serde_json::{json, Map, Value};
use std::path::PathBuf;
use std::process::ExitCode;

const AFTER_HELP: &str = "Typical day:
  dealcraft my                                  # my overdue, today and next 7 days
  dealcraft board                               # pipeline with EUR totals
  dealcraft lead-add \"Inbound pricing\" --person \"Joe Mocky\" --email joe@mocky.example
  dealcraft call deal_lead_convert --args '{\"id\":3,\"version\":1,\"value\":\"8.000,00\"}'
  dealcraft activity-add call \"Follow up\" --deal 7 --due 05.12.2026
  dealcraft move 7 4 --version 2                # deal 7 to stage 4
  dealcraft win 7 --version 3
Every MCP tool is also `dealcraft call <tool> --args JSON`. See HELP.md and docs/TOOLS.md.";

#[derive(Parser)]
#[command(name = "dealcraft", version, about = "Sales CRM for a small team: leads, organizations, contacts, deal pipelines, activities. CLI + MCP.", after_help = AFTER_HELP)]
struct Cli {
    /// Database. Default: $DEALCRAFT_DB or %LOCALAPPDATA%\dealcraft\dealcraft.db
    #[arg(long, global = true)]
    db: Option<PathBuf>,
    /// Print machine-readable JSON only.
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Overview: open pipeline, overdue activities, deals without a next step.
    Status,
    /// My overdue, today and next-7-days activities, open deals, new leads.
    My {
        #[arg(long)]
        owner: Option<String>,
    },
    /// Pipeline board with EUR totals per stage.
    Board {
        #[arg(long)]
        pipeline: Option<i64>,
    },
    /// List deals.
    Deals {
        #[arg(long)]
        owner: Option<String>,
        /// open, won or lost
        #[arg(long)]
        status: Option<String>,
    },
    /// One deal with history and activities.
    Deal { id: i64 },
    /// Add a deal.
    DealAdd {
        title: String,
        /// DE amount, e.g. 12.500,00
        #[arg(long)]
        value: Option<String>,
        #[arg(long)]
        currency: Option<String>,
        #[arg(long)]
        org: Option<i64>,
        #[arg(long)]
        contact: Option<i64>,
        /// Expected close, DD.MM.YYYY
        #[arg(long)]
        close: Option<String>,
        #[arg(long)]
        owner: Option<String>,
    },
    /// Move a deal to another stage.
    Move {
        id: i64,
        stage: i64,
        #[arg(long)]
        version: i64,
    },
    /// Mark a deal won.
    Win {
        id: i64,
        #[arg(long)]
        version: i64,
    },
    /// Mark a deal lost.
    Lose {
        id: i64,
        #[arg(long)]
        reason: String,
        #[arg(long)]
        version: i64,
    },
    /// List leads.
    Leads {
        /// new, qualified, disqualified or converted
        #[arg(long)]
        status: Option<String>,
    },
    /// Capture a lead (round robin when no owner).
    LeadAdd {
        title: String,
        #[arg(long)]
        person: Option<String>,
        #[arg(long)]
        org: Option<String>,
        #[arg(long)]
        email: Option<String>,
        #[arg(long)]
        source: Option<String>,
        #[arg(long)]
        owner: Option<String>,
    },
    /// Convert a lead into organization, contact and deal.
    Convert {
        id: i64,
        #[arg(long)]
        version: i64,
        #[arg(long)]
        value: Option<String>,
    },
    /// List activities.
    Activities {
        /// today, overdue, week or all
        #[arg(long, default_value = "all")]
        due: String,
        #[arg(long)]
        owner: Option<String>,
    },
    /// Plan an activity or log a note.
    ActivityAdd {
        /// call, meeting, task, email or note
        kind: String,
        subject: String,
        #[arg(long)]
        deal: Option<i64>,
        #[arg(long)]
        contact: Option<i64>,
        #[arg(long)]
        org: Option<i64>,
        #[arg(long)]
        lead: Option<i64>,
        /// DD.MM.YYYY
        #[arg(long)]
        due: Option<String>,
        /// HH:MM
        #[arg(long)]
        time: Option<String>,
    },
    /// Mark an activity done.
    Done {
        id: i64,
        #[arg(long)]
        version: i64,
    },
    /// List organizations.
    Orgs {
        #[arg(long)]
        query: Option<String>,
    },
    /// List contact people.
    Contacts {
        #[arg(long)]
        org: Option<i64>,
    },
    /// History after an event id.
    History {
        #[arg(long, default_value_t = 0)]
        since: i64,
    },
    /// Fill an empty database with DEMO data.
    DemoSeed,
    /// Call any tool with JSON arguments.
    Call {
        tool: String,
        #[arg(long, default_value = "{}")]
        args: String,
    },
    /// Print the tool catalog (JSON, or Markdown for docs/TOOLS.md).
    Tools {
        #[arg(long)]
        markdown: bool,
    },
    /// MCP stdio server.
    Mcp,
}

fn default_db() -> PathBuf {
    if let Ok(p) = std::env::var("DEALCRAFT_DB") {
        return PathBuf::from(p);
    }
    let base = std::env::var("LOCALAPPDATA")
        .or_else(|_| std::env::var("XDG_DATA_HOME"))
        .map(PathBuf::from)
        .or_else(|_| std::env::var("HOME").map(|h| PathBuf::from(h).join(".local").join("share")))
        .unwrap_or_else(|_| PathBuf::from("."));
    base.join("dealcraft").join("dealcraft.db")
}

/// Build an args object, dropping `None`s.
fn args(pairs: &[(&str, Value)]) -> Value {
    let mut m = Map::new();
    for (k, v) in pairs {
        if !v.is_null() {
            m.insert((*k).to_string(), v.clone());
        }
    }
    Value::Object(m)
}

fn to_tool(cmd: Cmd) -> Result<(String, Value), String> {
    let t = |n: &str, a: Value| Ok((n.to_string(), a));
    match cmd {
        Cmd::Status => t("deal_status", json!({})),
        Cmd::My { owner } => t("deal_my_work", args(&[("owner", json!(owner))])),
        Cmd::Board { pipeline } => t("deal_board", args(&[("pipeline_id", json!(pipeline))])),
        Cmd::Deals { owner, status } => t(
            "deal_list",
            args(&[("owner", json!(owner)), ("status", json!(status))]),
        ),
        Cmd::Deal { id } => t("deal_show", json!({ "id": id })),
        Cmd::DealAdd {
            title,
            value,
            currency,
            org,
            contact,
            close,
            owner,
        } => t(
            "deal_add",
            args(&[
                ("title", json!(title)),
                ("value", json!(value)),
                ("currency", json!(currency)),
                ("org_id", json!(org)),
                ("contact_id", json!(contact)),
                ("expected_close", json!(close)),
                ("owner", json!(owner)),
            ]),
        ),
        Cmd::Move { id, stage, version } => t(
            "deal_move",
            json!({ "id": id, "stage_id": stage, "version": version }),
        ),
        Cmd::Win { id, version } => t("deal_win", json!({ "id": id, "version": version })),
        Cmd::Lose {
            id,
            reason,
            version,
        } => t(
            "deal_lose",
            json!({ "id": id, "reason": reason, "version": version }),
        ),
        Cmd::Leads { status } => t("deal_lead_list", args(&[("status", json!(status))])),
        Cmd::LeadAdd {
            title,
            person,
            org,
            email,
            source,
            owner,
        } => t(
            "deal_lead_add",
            args(&[
                ("title", json!(title)),
                ("person_name", json!(person)),
                ("org_name", json!(org)),
                ("email", json!(email)),
                ("source", json!(source)),
                ("owner", json!(owner)),
            ]),
        ),
        Cmd::Convert { id, version, value } => t(
            "deal_lead_convert",
            args(&[
                ("id", json!(id)),
                ("version", json!(version)),
                ("value", json!(value)),
            ]),
        ),
        Cmd::Activities { due, owner } => t(
            "deal_activity_list",
            args(&[("due", json!(due)), ("owner", json!(owner))]),
        ),
        Cmd::ActivityAdd {
            kind,
            subject,
            deal,
            contact,
            org,
            lead,
            due,
            time,
        } => t(
            "deal_activity_add",
            args(&[
                ("kind", json!(kind)),
                ("subject", json!(subject)),
                ("deal_id", json!(deal)),
                ("contact_id", json!(contact)),
                ("org_id", json!(org)),
                ("lead_id", json!(lead)),
                ("due", json!(due)),
                ("time", json!(time)),
            ]),
        ),
        Cmd::Done { id, version } => t(
            "deal_activity_done",
            json!({ "id": id, "version": version }),
        ),
        Cmd::Orgs { query } => t("deal_org_list", args(&[("query", json!(query))])),
        Cmd::Contacts { org } => t("deal_contact_list", args(&[("org_id", json!(org))])),
        Cmd::History { since } => t("deal_history", json!({ "since": since })),
        Cmd::DemoSeed => t("deal_demo_seed", json!({})),
        Cmd::Call { tool, args } => {
            let v: Value =
                serde_json::from_str(&args).map_err(|e| format!("--args is not JSON: {e}"))?;
            if !v.is_object() {
                return Err("--args must be a JSON object".into());
            }
            Ok((tool, v))
        }
        Cmd::Tools { .. } | Cmd::Mcp => Err("internal: not a tool verb".into()),
    }
}

/// Error text for people: conflicts become "changed by X, reload".
fn human_error(e: &str) -> String {
    match craft_host::parse_conflict(e) {
        Some(c) => format!(
            "changed by {} since you read it (now version {}); reload and try again",
            c.changed_by, c.current["version"]
        ),
        None => e.to_string(),
    }
}

struct Host {
    ctx: Ctx,
}

impl ToolHost for Host {
    fn server_name(&self) -> &str {
        APP
    }
    fn server_version(&self) -> &str {
        VERSION
    }
    fn tools(&self) -> Vec<Value> {
        tools()
    }
    fn call(&mut self, name: &str, args: &Value) -> Result<Value, String> {
        call_tool(&mut self.ctx, name, args)
    }
}

fn cli_actor() -> String {
    let user = std::env::var("USERNAME")
        .or_else(|_| std::env::var("USER"))
        .unwrap_or_else(|_| "cli".into());
    format!("user:{user}")
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    if let Cmd::Tools { markdown } = cli.cmd {
        if markdown {
            print!("{}", tools_markdown(APP, &tools()));
        } else {
            println!(
                "{}",
                serde_json::to_string_pretty(&tools()).unwrap_or_default()
            );
        }
        return ExitCode::SUCCESS;
    }
    let db_path = cli.db.clone().unwrap_or_else(default_db);
    let (crm, migrated) = match Crm::open_reporting(&db_path) {
        Ok(x) => x,
        Err(e) => {
            eprintln!("dealcraft: cannot open {}: {e}", db_path.display());
            return ExitCode::FAILURE;
        }
    };
    if let Some(m) = migrated {
        eprintln!("dealcraft: database upgraded from v{} to v{}", m.from, m.to);
    }
    let is_mcp = matches!(cli.cmd, Cmd::Mcp);
    let actor = if is_mcp {
        "agent:mcp".to_string()
    } else {
        cli_actor()
    };
    let mut ctx = Ctx {
        crm,
        actor,
        today: None,
    };
    if is_mcp {
        eprintln!("[dealcraft] db {}", db_path.display());
        let mut host = Host { ctx };
        return match serve_stdio(&mut host) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("dealcraft mcp: {e}");
                ExitCode::FAILURE
            }
        };
    }
    let result = to_tool(cli.cmd).and_then(|(name, a)| call_tool(&mut ctx, &name, &a));
    match result {
        Ok(v) => {
            // Output is pretty JSON either way for now; `--json` is accepted so
            // scripts stay valid when a human renderer arrives.
            let _ = cli.json;
            println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("dealcraft: {}", human_error(&e));
            ExitCode::FAILURE
        }
    }
}
