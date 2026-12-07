//! dealcraft-core: the one entry point (`call_tool`) shared by the CLI, the
//! MCP server, the team host and (later) the window.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod bus;
mod demo;
pub mod host;
mod mail;
pub mod quote_doc;
mod quote_tools;
mod tools;

pub use bus::default_bus;
pub use craft_biz::bus::Bus;
pub use demo::demo_seed;
pub use host::{default_db, team_token, DealHost};
pub use tools::{is_known, is_read_only, tools, ToolDef, CATALOG};

use chrono::{Local, NaiveDate};
use craft_biz::Money;
use dealcraft_store::{
    weighted, ActivityFilter, ActivityKind, ActivityPatch, ContactPatch, Convert, Crm, CrmError,
    DealFilter, DealPatch, DealStatus, Due, LawfulBasis, LeadPatch, LeadStatus, NewActivity,
    NewContact, NewDeal, NewLead, NewOrg, OrgPatch,
};
use serde::Serialize;
use serde_json::{json, Map, Value};

pub const APP: &str = "dealcraft";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub struct Ctx {
    pub crm: Crm,
    /// `user:<name>`, `agent:<name>` or a bare name.
    pub actor: String,
    /// Fixed "today" for tests; None = the local date.
    pub today: Option<NaiveDate>,
    /// The craft bus; None = off (hand-overs report "off").
    pub bus: Option<Bus>,
}

impl Ctx {
    pub fn today(&self) -> NaiveDate {
        self.today.unwrap_or_else(|| Local::now().date_naive())
    }
}

/// Owner handle for an actor: prefix stripped, lowercased, other characters
/// turned into '-', at most 32 characters.
pub fn handle(actor: &str) -> String {
    let bare = actor
        .strip_prefix("user:")
        .or_else(|| actor.strip_prefix("agent:"))
        .unwrap_or(actor);
    let mut h: String = bare
        .trim()
        .to_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_lowercase() || c.is_ascii_digit() || "._-".contains(c) {
                c
            } else {
                '-'
            }
        })
        .collect();
    h.truncate(32);
    let h = h.trim_start_matches('.').to_string();
    if h.is_empty() {
        "user".into()
    } else {
        h
    }
}

fn is_agent(actor: &str) -> bool {
    actor.starts_with("agent:")
}

// ---------- argument helpers ----------

type R<T> = Result<T, String>;

fn err(e: CrmError) -> String {
    match e {
        CrmError::Conflict {
            current,
            changed_by,
        } => craft_host::conflict(current, &changed_by),
        other => other.to_string(),
    }
}

fn to_json<T: Serialize>(v: &T) -> R<Value> {
    serde_json::to_value(v).map_err(|e| e.to_string())
}

fn obj(a: &Value) -> &Map<String, Value> {
    static EMPTY: std::sync::OnceLock<Map<String, Value>> = std::sync::OnceLock::new();
    a.as_object().unwrap_or_else(|| EMPTY.get_or_init(Map::new))
}

fn req_str<'a>(a: &'a Value, k: &str) -> R<&'a str> {
    a.get(k)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("{k} is required"))
}

fn opt_str(a: &Value, k: &str) -> Option<String> {
    a.get(k).and_then(Value::as_str).map(str::to_string)
}

fn req_i64(a: &Value, k: &str) -> R<i64> {
    a.get(k)
        .and_then(Value::as_i64)
        .ok_or_else(|| format!("{k} is required (integer)"))
}

fn opt_i64(a: &Value, k: &str) -> R<Option<i64>> {
    match a.get(k) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_i64()
            .map(Some)
            .ok_or_else(|| format!("{k} must be an integer")),
    }
}

fn opt_bool(a: &Value, k: &str) -> R<Option<bool>> {
    match a.get(k) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_bool()
            .map(Some)
            .ok_or_else(|| format!("{k} must be true or false")),
    }
}

/// Missing = unchanged, null = clear, string = set.
fn patch_str(a: &Value, k: &str) -> R<Option<Option<String>>> {
    match obj(a).get(k) {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(None)),
        Some(Value::String(s)) => Ok(Some(Some(s.clone()))),
        Some(_) => Err(format!("{k} must be a string or null")),
    }
}

fn patch_i64(a: &Value, k: &str) -> R<Option<Option<i64>>> {
    match obj(a).get(k) {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(None)),
        Some(v) => v
            .as_i64()
            .map(|n| Some(Some(n)))
            .ok_or_else(|| format!("{k} must be an integer or null")),
    }
}

pub fn parse_date(s: &str) -> R<NaiveDate> {
    let s = s.trim();
    NaiveDate::parse_from_str(s, "%d.%m.%Y")
        .or_else(|_| NaiveDate::parse_from_str(s, "%Y-%m-%d"))
        .map_err(|_| format!("date {s:?}: use DD.MM.YYYY or YYYY-MM-DD"))
}

fn opt_date(a: &Value, k: &str) -> R<Option<NaiveDate>> {
    opt_str(a, k).map(|s| parse_date(&s)).transpose()
}

fn patch_date(a: &Value, k: &str) -> R<Option<Option<NaiveDate>>> {
    match patch_str(a, k)? {
        None => Ok(None),
        Some(None) => Ok(Some(None)),
        Some(Some(s)) => parse_date(&s).map(|d| Some(Some(d))),
    }
}

/// DE decimal ("1.000", "1,5") scaled by 10^places: parse_decimal("1,5", 3)
/// = 1500. More decimals than `places`, signs and junk are refused.
pub fn parse_decimal(s: &str, places: u32) -> R<i64> {
    let t = s.trim();
    let (whole, frac) = t.split_once(',').unwrap_or((t, ""));
    let whole: String = whole.chars().filter(|c| *c != '.').collect();
    let bad = || format!("number {s:?}: use digits like 1.000 or 1,5");
    if whole.is_empty()
        || !whole.chars().all(|c| c.is_ascii_digit())
        || !frac.chars().all(|c| c.is_ascii_digit())
        || whole.len() > 12
    {
        return Err(bad());
    }
    if frac.len() > places as usize {
        return Err(format!("number {s:?}: at most {places} decimals"));
    }
    let scale = 10_i64.pow(places);
    let w: i64 = whole.parse().map_err(|_| bad())?;
    let f: i64 = if frac.is_empty() {
        0
    } else {
        format!("{frac:0<width$}", width = places as usize)
            .parse()
            .map_err(|_| bad())?
    };
    Ok(w * scale + f)
}

/// Quantity in thousandths: "1,5" -> 1500.
pub fn parse_qty(s: &str) -> R<i64> {
    parse_decimal(s, 3)
}

/// DE money string ("12.500,00", "99") -> cents. Negative refused.
pub fn parse_money(s: &str) -> R<i64> {
    let m = Money::parse_de(s.trim()).map_err(|e| format!("amount {s:?}: {e}"))?;
    if m.is_negative() {
        return Err(format!("amount {s:?} cannot be negative"));
    }
    Ok(m.cents())
}

fn opt_money(a: &Value, k: &str) -> R<Option<i64>> {
    match a.get(k) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => parse_money(s).map(Some),
        Some(_) => Err(format!("{k} must be a string like \"12.500,00\"")),
    }
}

fn opt_basis(a: &Value) -> R<Option<LawfulBasis>> {
    opt_str(a, "lawful_basis")
        .map(|s| s.parse::<LawfulBasis>().map_err(err))
        .transpose()
}

fn opt_parse<T: std::str::FromStr<Err = CrmError>>(a: &Value, k: &str) -> R<Option<T>> {
    opt_str(a, k)
        .map(|s| s.parse::<T>().map_err(err))
        .transpose()
}

// ---------- owners ----------

/// The caller as default owner: users only, upserted as an active owner on
/// first use. Agents never become owners by default.
fn caller_owner(ctx: &mut Ctx) -> R<Option<String>> {
    if is_agent(&ctx.actor) {
        return Ok(None);
    }
    let h = handle(&ctx.actor);
    match ctx.crm.owner_get(&h) {
        Ok(o) if o.active => Ok(Some(h)),
        Ok(_) => Ok(None),
        Err(CrmError::NotFound(_)) => {
            ctx.crm.owner_upsert(&h, &h, &ctx.actor).map_err(err)?;
            Ok(Some(h))
        }
        Err(e) => Err(err(e)),
    }
}

fn owner_or_caller(ctx: &mut Ctx, a: &Value) -> R<Option<String>> {
    match opt_str(a, "owner") {
        Some(o) => Ok(Some(o)),
        None => caller_owner(ctx),
    }
}

// ---------- composite reads ----------

fn status(ctx: &Ctx) -> R<Value> {
    let c = &ctx.crm;
    let today = ctx.today();
    let open = c
        .deal_list(&DealFilter {
            status: Some(DealStatus::Open),
            ..Default::default()
        })
        .map_err(err)?;
    let pipelines = c.pipeline_list().map_err(err)?;
    let prob = |stage_id: i64| -> u8 {
        pipelines
            .iter()
            .flat_map(|p| p.stages.iter())
            .find(|s| s.id == stage_id)
            .map(|s| s.probability)
            .unwrap_or(0)
    };
    let eur: Vec<_> = open.iter().filter(|d| d.currency == "EUR").collect();
    let overdue = c
        .activity_list(
            &ActivityFilter {
                due: Due::Overdue,
                ..Default::default()
            },
            today,
        )
        .map_err(err)?;
    Ok(json!({
        "open_deals": open.len(),
        "eur_total_cents": eur.iter().map(|d| d.value_cents).sum::<i64>(),
        "eur_weighted_cents": eur.iter().map(|d| weighted(d.value_cents, prob(d.stage_id))).sum::<i64>(),
        "other_currency_open": open.len() - eur.len(),
        "overdue_activities": overdue.len(),
        "deals_without_next_activity": c.deals_without_next_activity(today).map_err(err)?,
        "new_leads": c.lead_list(Some(LeadStatus::New), None).map_err(err)?.len(),
        "owners": c.owner_list().map_err(err)?.into_iter().filter(|o| o.active).count(),
        "today": today.format("%Y-%m-%d").to_string(),
    }))
}

fn my_work(ctx: &Ctx, a: &Value) -> R<Value> {
    let owner = opt_str(a, "owner").unwrap_or_else(|| handle(&ctx.actor));
    let today = ctx.today();
    let c = &ctx.crm;
    let acts = |due: Due| {
        c.activity_list(
            &ActivityFilter {
                owner: Some(owner.clone()),
                due,
                ..Default::default()
            },
            today,
        )
        .map_err(err)
    };
    let week: Vec<_> = acts(Due::Week)?
        .into_iter()
        .filter(|x| x.due_date.is_some_and(|d| d > today))
        .collect();
    Ok(json!({
        "owner": owner,
        "overdue": acts(Due::Overdue)?,
        "today": acts(Due::Today)?,
        "next_7_days": week,
        "open_deals": c.deal_list(&DealFilter { owner: Some(owner.clone()), status: Some(DealStatus::Open), ..Default::default() }).map_err(err)?,
        "new_leads": c.lead_list(Some(LeadStatus::New), Some(&owner)).map_err(err)?,
    }))
}

fn deal_show(ctx: &Ctx, id: i64) -> R<Value> {
    let c = &ctx.crm;
    let d = c.deal_get(id).map_err(err)?;
    let stage = c.stage_get(d.stage_id).map_err(err)?;
    let acts = c
        .activity_list(
            &ActivityFilter {
                deal_id: Some(id),
                include_done: true,
                ..Default::default()
            },
            ctx.today(),
        )
        .map_err(err)?;
    let today = ctx.today();
    let next = acts
        .iter()
        .find(|x| !x.done && x.due_date.is_none_or(|due| due >= today))
        .cloned();
    Ok(json!({
        "deal": d,
        "stage": stage,
        "weighted_cents": if d.currency == "EUR" { Some(weighted(d.value_cents, stage.probability)) } else { None },
        "organization": d.org_id.map(|o| c.org_get(o)).transpose().map_err(err)?,
        "contact": d.contact_id.map(|p| c.contact_get(p)).transpose().map_err(err)?,
        "stage_history": c.deal_history(id).map_err(err)?,
        "activities": acts,
        "next_activity": next,
        "quotes": c.quote_list(Some(id), today).map_err(err)?,
        "mail": c.mail_list(None, Some(id)).map_err(err)?,
    }))
}

fn board(ctx: &Ctx, a: &Value) -> R<Value> {
    let c = &ctx.crm;
    let pid = match opt_i64(a, "pipeline_id")? {
        Some(p) => p,
        None => c
            .pipeline_list()
            .map_err(err)?
            .first()
            .map(|p| p.id)
            .ok_or("no pipeline exists")?,
    };
    let b = c.board(pid).map_err(err)?;
    let mut v = to_json(&b)?;
    v["no_next_activity"] = json!(c.deals_without_next_activity(ctx.today()).map_err(err)?);
    Ok(v)
}

fn linked_activities(ctx: &Ctx, f: ActivityFilter) -> R<Value> {
    to_json(
        &ctx.crm
            .activity_list(
                &ActivityFilter {
                    include_done: true,
                    ..f
                },
                ctx.today(),
            )
            .map_err(err)?,
    )
}

// ---------- dispatch ----------

/// Run one tool. Errors are user-readable strings; a stale version comes
/// back as a craft-host conflict (HTTP 409 through the team host).
pub fn call_tool(ctx: &mut Ctx, name: &str, a: &Value) -> R<Value> {
    let name = craft_biz::mcp::normalize_tool_name(name);
    if !is_known(&name) {
        return Err(format!("unknown tool {name}"));
    }
    let actor = ctx.actor.clone();
    let today = ctx.today();
    match name.as_str() {
        n if n.starts_with("deal_mail_") || n == "deal_quote_mail_draft" => mail::call(ctx, n, a),
        "deal_contract_request"
        | "deal_inbox_drain"
        | "deal_outbox_list"
        | "deal_pipeline_send_tasks" => bus::call(ctx, &name, a),
        n if n.starts_with("deal_quote_") || n.starts_with("deal_company_") => {
            quote_tools::call(ctx, n, a)
        }
        "deal_status" => status(ctx),
        "deal_my_work" => my_work(ctx, a),
        "deal_owner_list" => to_json(&ctx.crm.owner_list().map_err(err)?),
        "deal_owner_upsert" => {
            let h = req_str(a, "handle")?;
            let display = opt_str(a, "display").unwrap_or_else(|| h.to_string());
            to_json(&ctx.crm.owner_upsert(h, &display, &actor).map_err(err)?)
        }
        "deal_owner_active" => {
            let active = opt_bool(a, "active")?.ok_or("active is required")?;
            to_json(
                &ctx.crm
                    .owner_set_active(req_str(a, "handle")?, active, &actor)
                    .map_err(err)?,
            )
        }

        "deal_org_list" => match opt_str(a, "query") {
            Some(q) => to_json(&ctx.crm.org_find(&q).map_err(err)?),
            None => to_json(&ctx.crm.org_list().map_err(err)?),
        },
        "deal_org_show" => {
            let id = req_i64(a, "id")?;
            let c = &ctx.crm;
            Ok(json!({
                "organization": c.org_get(id).map_err(err)?,
                "contacts": c.contact_list(Some(id)).map_err(err)?,
                "deals": c.deal_list(&DealFilter { org_id: Some(id), ..Default::default() }).map_err(err)?,
                "activities": linked_activities(ctx, ActivityFilter { org_id: Some(id), ..Default::default() })?,
            }))
        }
        "deal_org_add" => {
            let o = NewOrg {
                name: req_str(a, "name")?.into(),
                domain: opt_str(a, "domain"),
                phone: opt_str(a, "phone"),
                owner: opt_str(a, "owner"),
                notes: opt_str(a, "notes").unwrap_or_default(),
            };
            to_json(&ctx.crm.org_add(&o, &actor).map_err(err)?)
        }
        "deal_org_update" => {
            let p = OrgPatch {
                name: opt_str(a, "name"),
                domain: patch_str(a, "domain")?,
                phone: patch_str(a, "phone")?,
                owner: patch_str(a, "owner")?,
                notes: opt_str(a, "notes"),
            };
            to_json(
                &ctx.crm
                    .org_update(req_i64(a, "id")?, req_i64(a, "version")?, &p, &actor)
                    .map_err(err)?,
            )
        }

        "deal_contact_list" => to_json(&ctx.crm.contact_list(opt_i64(a, "org_id")?).map_err(err)?),
        "deal_contact_show" => {
            let id = req_i64(a, "id")?;
            let c = &ctx.crm;
            let p = c.contact_get(id).map_err(err)?;
            Ok(json!({
                "organization": p.org_id.map(|o| c.org_get(o)).transpose().map_err(err)?,
                "contact": p,
                "deals": c.deal_list(&DealFilter { contact_id: Some(id), ..Default::default() }).map_err(err)?,
                "activities": linked_activities(ctx, ActivityFilter { contact_id: Some(id), ..Default::default() })?,
            }))
        }
        "deal_contact_add" => {
            let c = NewContact {
                org_id: opt_i64(a, "org_id")?,
                first_name: opt_str(a, "first_name").unwrap_or_default(),
                last_name: opt_str(a, "last_name").unwrap_or_default(),
                role: opt_str(a, "role"),
                email: opt_str(a, "email"),
                phone: opt_str(a, "phone"),
                owner: opt_str(a, "owner"),
                source: opt_str(a, "source").unwrap_or_default(),
                lawful_basis: opt_basis(a)?.unwrap_or_default(),
                notes: opt_str(a, "notes").unwrap_or_default(),
            };
            to_json(&ctx.crm.contact_add(&c, &actor).map_err(err)?)
        }
        "deal_contact_update" => {
            let p = ContactPatch {
                org_id: patch_i64(a, "org_id")?,
                first_name: opt_str(a, "first_name"),
                last_name: opt_str(a, "last_name"),
                role: patch_str(a, "role")?,
                email: patch_str(a, "email")?,
                phone: patch_str(a, "phone")?,
                owner: patch_str(a, "owner")?,
                source: opt_str(a, "source"),
                lawful_basis: opt_basis(a)?,
                notes: opt_str(a, "notes"),
            };
            to_json(
                &ctx.crm
                    .contact_update(req_i64(a, "id")?, req_i64(a, "version")?, &p, &actor)
                    .map_err(err)?,
            )
        }

        "deal_lead_list" => {
            let st: Option<LeadStatus> = opt_parse(a, "status")?;
            to_json(
                &ctx.crm
                    .lead_list(st, opt_str(a, "owner").as_deref())
                    .map_err(err)?,
            )
        }
        "deal_lead_show" => {
            let id = req_i64(a, "id")?;
            Ok(json!({
                "lead": ctx.crm.lead_get(id).map_err(err)?,
                "activities": linked_activities(ctx, ActivityFilter { lead_id: Some(id), ..Default::default() })?,
            }))
        }
        "deal_lead_add" => {
            let l = NewLead {
                title: req_str(a, "title")?.into(),
                person_name: opt_str(a, "person_name"),
                org_name: opt_str(a, "org_name"),
                email: opt_str(a, "email"),
                phone: opt_str(a, "phone"),
                source: opt_str(a, "source").unwrap_or_default(),
                lawful_basis: opt_basis(a)?.unwrap_or_default(),
                owner: opt_str(a, "owner"),
                notes: opt_str(a, "notes").unwrap_or_default(),
            };
            to_json(&ctx.crm.lead_add(&l, &actor).map_err(err)?)
        }
        "deal_lead_update" => {
            let p = LeadPatch {
                title: opt_str(a, "title"),
                person_name: patch_str(a, "person_name")?,
                org_name: patch_str(a, "org_name")?,
                email: patch_str(a, "email")?,
                phone: patch_str(a, "phone")?,
                source: opt_str(a, "source"),
                lawful_basis: opt_basis(a)?,
                owner: patch_str(a, "owner")?,
                notes: opt_str(a, "notes"),
                status: opt_parse(a, "status")?,
            };
            to_json(
                &ctx.crm
                    .lead_update(req_i64(a, "id")?, req_i64(a, "version")?, &p, &actor)
                    .map_err(err)?,
            )
        }
        "deal_lead_disqualify" => to_json(
            &ctx.crm
                .lead_disqualify(
                    req_i64(a, "id")?,
                    req_i64(a, "version")?,
                    req_str(a, "reason")?,
                    &actor,
                )
                .map_err(err)?,
        ),
        "deal_lead_convert" => {
            let cv = Convert {
                deal_title: opt_str(a, "title"),
                value_cents: opt_money(a, "value")?.unwrap_or(0),
                currency: opt_str(a, "currency"),
                pipeline_id: opt_i64(a, "pipeline_id")?,
                expected_close: opt_date(a, "expected_close")?,
            };
            to_json(
                &ctx.crm
                    .lead_convert(req_i64(a, "id")?, req_i64(a, "version")?, &cv, &actor)
                    .map_err(err)?,
            )
        }

        "deal_pipeline_list" => to_json(&ctx.crm.pipeline_list().map_err(err)?),
        "deal_pipeline_add" => {
            let stages = a
                .get("stages")
                .and_then(Value::as_array)
                .ok_or("stages is required: [{name, probability}]")?;
            let mut list: Vec<(String, u8)> = Vec::with_capacity(stages.len());
            for s in stages {
                let n = s
                    .get("name")
                    .and_then(Value::as_str)
                    .ok_or("each stage needs a name")?;
                let p = s
                    .get("probability")
                    .and_then(Value::as_u64)
                    .and_then(|p| u8::try_from(p).ok())
                    .ok_or("each stage needs a probability 0-100")?;
                list.push((n.to_string(), p));
            }
            let refs: Vec<(&str, u8)> = list.iter().map(|(n, p)| (n.as_str(), *p)).collect();
            to_json(
                &ctx.crm
                    .pipeline_add(req_str(a, "name")?, &refs, &actor)
                    .map_err(err)?,
            )
        }
        "deal_stage_add" => {
            let p = u8::try_from(req_i64(a, "probability")?)
                .map_err(|_| "probability is 0-100".to_string())?;
            to_json(
                &ctx.crm
                    .stage_add(
                        req_i64(a, "pipeline_id")?,
                        req_str(a, "name")?,
                        p,
                        opt_i64(a, "position")?,
                        &actor,
                    )
                    .map_err(err)?,
            )
        }
        "deal_stage_update" => {
            let p = opt_i64(a, "probability")?
                .map(|p| u8::try_from(p).map_err(|_| "probability is 0-100".to_string()))
                .transpose()?;
            to_json(
                &ctx.crm
                    .stage_update(
                        req_i64(a, "id")?,
                        opt_str(a, "name").as_deref(),
                        p,
                        opt_i64(a, "position")?,
                        &actor,
                    )
                    .map_err(err)?,
            )
        }
        "deal_stage_delete" => {
            let id = req_i64(a, "id")?;
            ctx.crm.stage_delete(id, &actor).map_err(err)?;
            Ok(json!({ "deleted": id }))
        }

        "deal_list" => {
            let f = DealFilter {
                pipeline_id: opt_i64(a, "pipeline_id")?,
                stage_id: opt_i64(a, "stage_id")?,
                owner: opt_str(a, "owner"),
                status: opt_parse(a, "status")?,
                org_id: opt_i64(a, "org_id")?,
                contact_id: opt_i64(a, "contact_id")?,
            };
            to_json(&ctx.crm.deal_list(&f).map_err(err)?)
        }
        "deal_show" => deal_show(ctx, req_i64(a, "id")?),
        "deal_board" => board(ctx, a),
        "deal_add" => {
            let value = opt_money(a, "value")?.unwrap_or(0);
            let expected = opt_date(a, "expected_close")?;
            let owner = owner_or_caller(ctx, a)?;
            let d = NewDeal {
                title: req_str(a, "title")?.into(),
                pipeline_id: opt_i64(a, "pipeline_id")?,
                stage_id: opt_i64(a, "stage_id")?,
                org_id: opt_i64(a, "org_id")?,
                contact_id: opt_i64(a, "contact_id")?,
                value_cents: value,
                currency: opt_str(a, "currency"),
                expected_close: expected,
                owner,
                recurring_months: opt_i64(a, "recurring_months")?,
            };
            to_json(&ctx.crm.deal_add(&d, &actor).map_err(err)?)
        }
        "deal_update" => {
            let p = DealPatch {
                title: opt_str(a, "title"),
                org_id: patch_i64(a, "org_id")?,
                contact_id: patch_i64(a, "contact_id")?,
                value_cents: opt_money(a, "value")?,
                currency: opt_str(a, "currency"),
                expected_close: patch_date(a, "expected_close")?,
                owner: patch_str(a, "owner")?,
                commit: opt_bool(a, "commit")?,
                recurring_months: patch_i64(a, "recurring_months")?,
            };
            to_json(
                &ctx.crm
                    .deal_update(req_i64(a, "id")?, req_i64(a, "version")?, &p, &actor)
                    .map_err(err)?,
            )
        }
        "deal_move" => to_json(
            &ctx.crm
                .deal_move(
                    req_i64(a, "id")?,
                    req_i64(a, "version")?,
                    req_i64(a, "stage_id")?,
                    &actor,
                )
                .map_err(err)?,
        ),
        "deal_win" => {
            let on = opt_date(a, "on")?.unwrap_or(today);
            let d = ctx
                .crm
                .deal_win(req_i64(a, "id")?, req_i64(a, "version")?, on, &actor)
                .map_err(err)?;
            bus::after_win(ctx, &d)
        }
        "deal_lose" => {
            let on = opt_date(a, "on")?.unwrap_or(today);
            to_json(
                &ctx.crm
                    .deal_lose(
                        req_i64(a, "id")?,
                        req_i64(a, "version")?,
                        req_str(a, "reason")?,
                        on,
                        &actor,
                    )
                    .map_err(err)?,
            )
        }
        "deal_reopen" => to_json(
            &ctx.crm
                .deal_reopen(req_i64(a, "id")?, req_i64(a, "version")?, &actor)
                .map_err(err)?,
        ),

        "deal_activity_list" => {
            let f = ActivityFilter {
                owner: opt_str(a, "owner"),
                due: opt_parse(a, "due")?.unwrap_or_default(),
                include_done: opt_bool(a, "include_done")?.unwrap_or(false),
                deal_id: opt_i64(a, "deal_id")?,
                contact_id: opt_i64(a, "contact_id")?,
                org_id: opt_i64(a, "org_id")?,
                lead_id: opt_i64(a, "lead_id")?,
            };
            to_json(&ctx.crm.activity_list(&f, today).map_err(err)?)
        }
        "deal_activity_add" => {
            let kind: ActivityKind = req_str(a, "kind")?.parse().map_err(err)?;
            let due = opt_date(a, "due")?;
            let owner = owner_or_caller(ctx, a)?;
            let n = NewActivity {
                kind,
                subject: req_str(a, "subject")?.into(),
                due_date: due,
                due_time: opt_str(a, "time"),
                duration_min: opt_i64(a, "duration_min")?,
                owner,
                deal_id: opt_i64(a, "deal_id")?,
                contact_id: opt_i64(a, "contact_id")?,
                org_id: opt_i64(a, "org_id")?,
                lead_id: opt_i64(a, "lead_id")?,
                notes: opt_str(a, "notes").unwrap_or_default(),
            };
            let act = ctx.crm.activity_add(&n, &actor).map_err(err)?;
            bus::after_activity(ctx, &act)
        }
        "deal_activity_update" => {
            let p = ActivityPatch {
                kind: opt_parse(a, "kind")?,
                subject: opt_str(a, "subject"),
                due_date: patch_date(a, "due")?,
                due_time: patch_str(a, "time")?,
                duration_min: patch_i64(a, "duration_min")?,
                owner: patch_str(a, "owner")?,
                notes: opt_str(a, "notes"),
            };
            to_json(
                &ctx.crm
                    .activity_update(req_i64(a, "id")?, req_i64(a, "version")?, &p, &actor)
                    .map_err(err)?,
            )
        }
        "deal_activity_done" => {
            let done = opt_bool(a, "done")?.unwrap_or(true);
            to_json(
                &ctx.crm
                    .activity_done(
                        req_i64(a, "id")?,
                        req_i64(a, "version")?,
                        done,
                        today,
                        &actor,
                    )
                    .map_err(err)?,
            )
        }

        "deal_reassign" => ctx
            .crm
            .reassign(req_str(a, "from")?, req_str(a, "to")?, &actor)
            .map_err(err),
        "deal_gdpr_export" => match (opt_i64(a, "contact")?, opt_i64(a, "lead")?) {
            (Some(c), None) => ctx.crm.gdpr_export_contact(c).map_err(err),
            (None, Some(l)) => ctx.crm.gdpr_export_lead(l).map_err(err),
            _ => Err("give exactly one of contact or lead".into()),
        },
        "deal_gdpr_erase" => {
            if opt_bool(a, "confirm")? != Some(true) {
                return Err("erasing personal data cannot be undone: pass confirm=true".into());
            }
            match (opt_i64(a, "contact")?, opt_i64(a, "lead")?) {
                (Some(c), None) => ctx.crm.gdpr_erase_contact(c, &actor).map_err(err),
                (None, Some(l)) => ctx.crm.gdpr_erase_lead(l, &actor).map_err(err),
                _ => Err("give exactly one of contact or lead".into()),
            }
        }
        "deal_history" => {
            let since = opt_i64(a, "since")?.unwrap_or(0);
            let limit = opt_i64(a, "limit")?.unwrap_or(100).clamp(1, 500);
            to_json(
                &ctx.crm
                    .events_since(since, usize::try_from(limit).unwrap_or(100))
                    .map_err(err)?,
            )
        }
        "deal_demo_seed" => demo_seed(ctx),
        other => Err(format!("unknown tool {other}")),
    }
}
