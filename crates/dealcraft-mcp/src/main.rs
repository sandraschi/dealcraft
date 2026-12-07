//! `dealcraft`: CLI and MCP stdio server in one binary.
//!
//! Every CLI verb builds the same tool-argument JSON an MCP client would send
//! and goes through `call_tool`, so CLI and MCP share one code path. In `mcp`
//! mode stdout carries only JSON-RPC; logs go to stderr.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use clap::{Parser, Subcommand};
use craft_biz::mcp::{serve_stdio, tools_markdown, ToolHost};
use craft_host::client::{CommandSink, RemoteSink, SinkError};
use dealcraft_core::{call_tool, tools, Ctx, DealHost, APP, VERSION};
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
    /// Team host URL (e.g. http://goliath:14135). Every verb, and `mcp`, then runs
    /// on the host with your saved token (`dealcraft login`) or $DEALCRAFT_TOKEN.
    #[arg(long, global = true)]
    server: Option<String>,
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
    /// List quotes (of one deal).
    Quotes {
        #[arg(long)]
        deal: Option<i64>,
    },
    /// One quote with lines and totals.
    Quote { id: i64 },
    /// New draft quote for a deal (valid 30 days unless --valid-until).
    QuoteAdd {
        deal: i64,
        /// DD.MM.YYYY
        #[arg(long)]
        valid_until: Option<String>,
    },
    /// Add a line to a draft quote.
    QuoteLine {
        id: i64,
        #[arg(long)]
        version: i64,
        description: String,
        /// e.g. 2 or 1,5 (default 1)
        #[arg(long)]
        qty: Option<String>,
        /// Net unit price, DE amount
        #[arg(long)]
        price: String,
        /// VAT percent: 0, 10, 13 or 20 (default 20)
        #[arg(long)]
        vat: Option<i64>,
    },
    /// Mark a draft quote sent.
    QuoteSend {
        id: i64,
        #[arg(long)]
        version: i64,
    },
    /// Customer accepted the quote (hands it to billcraft when the bus is on).
    QuoteAccept {
        id: i64,
        #[arg(long)]
        version: i64,
    },
    /// Write the quote as PDF (needs Typst) or, with --typ, Typst source only.
    QuotePdf {
        id: i64,
        #[arg(long)]
        out: String,
        #[arg(long)]
        typ: bool,
    },
    /// Log e-mails: an .eml file, a folder of .eml files or a maildir.
    MailIngest { path: String },
    /// Apply waiting craft-bus events (web forms, renewals, expansions).
    Inbox,
    /// Hand-overs sent to other crafts and their state.
    Outbox,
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
    /// Run the team host (craft-host): one process owns the database, the team
    /// connects with `--server`. Prints the first owner's token once.
    Serve {
        #[arg(long, default_value_t = DEFAULT_PORT)]
        port: u16,
        /// Address to listen on. Localhost by default; LAN or Tailscale addresses on request.
        #[arg(long, default_value = "127.0.0.1")]
        bind: String,
        /// Name of the first owner when the users file is new (default: your user name).
        #[arg(long)]
        owner: Option<String>,
        /// Start a throwaway host, check it answers, exit.
        #[arg(long)]
        smoke: bool,
    },
    /// Save your token for a team host (Windows Credential Manager).
    Login {
        #[arg(long)]
        token: String,
    },
}

/// Registered in mcp-central-docs operations/WEBAPP_PORTS.md.
const DEFAULT_PORT: u16 = 14135;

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
        Cmd::Quotes { deal } => t("deal_quote_list", args(&[("deal_id", json!(deal))])),
        Cmd::Quote { id } => t("deal_quote_show", json!({ "id": id })),
        Cmd::QuoteAdd { deal, valid_until } => t(
            "deal_quote_create",
            args(&[
                ("deal_id", json!(deal)),
                ("valid_until", json!(valid_until)),
            ]),
        ),
        Cmd::QuoteLine {
            id,
            version,
            description,
            qty,
            price,
            vat,
        } => t(
            "deal_quote_line_add",
            args(&[
                ("id", json!(id)),
                ("version", json!(version)),
                ("description", json!(description)),
                ("qty", json!(qty)),
                ("unit_price", json!(price)),
                ("vat", json!(vat)),
            ]),
        ),
        Cmd::QuoteSend { id, version } => {
            t("deal_quote_send", json!({ "id": id, "version": version }))
        }
        Cmd::QuoteAccept { id, version } => {
            t("deal_quote_accept", json!({ "id": id, "version": version }))
        }
        Cmd::QuotePdf { id, out, typ } => t(
            "deal_quote_render",
            json!({ "id": id, "out_dir": out, "format": if typ { "typ" } else { "pdf" } }),
        ),
        Cmd::MailIngest { path } => t("deal_mail_ingest", json!({ "path": path })),
        Cmd::Inbox => t("deal_inbox_drain", json!({})),
        Cmd::Outbox => t("deal_outbox_list", json!({})),
        Cmd::Call { tool, args } => {
            let v: Value =
                serde_json::from_str(&args).map_err(|e| format!("--args is not JSON: {e}"))?;
            if !v.is_object() {
                return Err("--args must be a JSON object".into());
            }
            Ok((tool, v))
        }
        Cmd::Tools { .. } | Cmd::Mcp | Cmd::Serve { .. } | Cmd::Login { .. } => {
            Err("internal: not a tool verb".into())
        }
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

/// MCP server that forwards to a team host.
struct RemoteHost {
    sink: RemoteSink,
}

impl ToolHost for RemoteHost {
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
        self.sink.call(name, args).map_err(|e| match e {
            SinkError::Conflict(c) => craft_host::conflict(c.current, &c.changed_by),
            other => other.to_string(),
        })
    }
}

/// Exit codes: 1 error, 3 host not reachable, 4 changed by someone else.
fn sink_exit(e: &SinkError) -> ExitCode {
    eprintln!("dealcraft: {e}");
    match e {
        SinkError::Offline(_) => ExitCode::from(3),
        SinkError::Conflict(_) => ExitCode::from(4),
        _ => ExitCode::FAILURE,
    }
}

fn remote(url: &str) -> Result<RemoteSink, String> {
    let token = dealcraft_core::team_token(url)?;
    RemoteSink::new(url, &token).map_err(|e| e.to_string())
}

/// Every verb through a team host.
fn run_remote(url: &str, cmd: Cmd) -> ExitCode {
    if let Cmd::Login { token } = cmd {
        let mut sink = match RemoteSink::new(url, &token) {
            Ok(s) => s,
            Err(e) => return sink_exit(&e),
        };
        if let Err(e) = sink.call("deal_status", &json!({})) {
            return sink_exit(&e);
        }
        return match craft_host::tokens::save_token(APP, url, &token) {
            Ok(()) => {
                println!("Token for {url} saved in the credential store.");
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("dealcraft login: token works but could not be saved: {e}");
                ExitCode::FAILURE
            }
        };
    }
    let mut sink = match remote(url) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("dealcraft: {e}");
            return ExitCode::FAILURE;
        }
    };
    if let Cmd::Mcp = cmd {
        eprintln!("[dealcraft] MCP through team host {url}");
        let mut host = RemoteHost { sink };
        return match serve_stdio(&mut host) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("dealcraft mcp: {e}");
                ExitCode::FAILURE
            }
        };
    }
    let (name, a) = match to_tool(cmd) {
        Ok(x) => x,
        Err(e) => {
            eprintln!("dealcraft: {e}");
            return ExitCode::FAILURE;
        }
    };
    match sink.call(&name, &a) {
        Ok(v) => {
            println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
            ExitCode::SUCCESS
        }
        Err(e) => sink_exit(&e),
    }
}

fn serve_cmd(
    db_path: &std::path::Path,
    port: u16,
    bind: &str,
    owner: Option<String>,
    smoke: bool,
) -> ExitCode {
    if smoke {
        return match DealHost::new_memory()
            .and_then(|h| craft_host::smoke(h).map_err(|e| e.to_string()))
        {
            Ok(v) => {
                println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
                if v["ok"] == true {
                    ExitCode::SUCCESS
                } else {
                    ExitCode::FAILURE
                }
            }
            Err(e) => {
                eprintln!("dealcraft serve --smoke: {e}");
                ExitCode::FAILURE
            }
        };
    }
    let addr: std::net::SocketAddr = match format!("{bind}:{port}")
        .parse()
        .or_else(|_| format!("[{bind}]:{port}").parse())
    {
        Ok(a) => a,
        Err(_) => {
            eprintln!("dealcraft serve: {bind:?} is not an IP address");
            return ExitCode::FAILURE;
        }
    };
    let crm = match Crm::open(db_path) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("dealcraft: cannot open {}: {e}", db_path.display());
            return ExitCode::FAILURE;
        }
    };
    let users_db = db_path.with_extension("users.db");
    let data_dir = db_path
        .parent()
        .map(|p| p.join("host"))
        .unwrap_or_else(|| PathBuf::from("host"));
    let owner = owner.unwrap_or_else(|| dealcraft_core::handle(&cli_actor()));
    match craft_host::bootstrap_owner(&users_db, &owner) {
        Ok(Some(token)) => {
            println!("First owner {owner:?} created. Token (shown once, keep it safe):\n  {token}");
            println!("On each machine: dealcraft login --server http://<this-host>:{port} --token <token>");
        }
        Ok(None) => {}
        Err(e) => {
            eprintln!("dealcraft serve: users file {}: {e}", users_db.display());
            return ExitCode::FAILURE;
        }
    }
    let host = DealHost {
        ctx: Ctx {
            crm,
            actor: "system".into(),
            today: None,
            bus: dealcraft_core::default_bus(),
        },
        serving: true,
    };
    match craft_host::serve(
        host,
        craft_host::HostConfig {
            bind: addr,
            users_db,
            data_dir,
        },
    ) {
        Ok(handle) => {
            println!(
                "dealcraft team host on http://{} (Ctrl+C to stop)",
                handle.local_addr
            );
            loop {
                std::thread::park();
            }
        }
        Err(e) => {
            eprintln!("dealcraft serve: {e}");
            ExitCode::FAILURE
        }
    }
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
    let db_path = cli.db.clone().unwrap_or_else(dealcraft_core::default_db);
    if let Cmd::Serve {
        port,
        bind,
        owner,
        smoke,
    } = cli.cmd
    {
        return serve_cmd(&db_path, port, &bind, owner, smoke);
    }
    if let Some(url) = cli.server.clone() {
        return run_remote(&url, cli.cmd);
    }
    if let Cmd::Login { .. } = cli.cmd {
        eprintln!("dealcraft login needs --server <url>");
        return ExitCode::FAILURE;
    }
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
        bus: dealcraft_core::default_bus(),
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
