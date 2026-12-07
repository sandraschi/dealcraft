//! The craft bus: hand-over to gaincraft, contractcraft, billcraft and
//! taskcraft, and the inbox from formcraft (web-to-lead) and gaincraft
//! (renewals, expansions).
//!
//! A failed emit never undoes the write that caused it: the result carries
//! `"bus": {"error": ...}` and the user can repeat the hand-over.

use super::{err, opt_i64, parse_date, req_i64, to_json, Ctx, APP, R};
use crate::quote_tools::customer;
use craft_biz::bus::Bus;
use dealcraft_store::{
    Activity, ActivityKind, Crm, Deal, DealStatus, LawfulBasis, NewActivity, NewDeal, NewLead,
    NewOrg, Quote,
};
use serde_json::{json, Map, Value};

/// `DEALCRAFT_BUS=off` disables the bus; otherwise the shared craft bus root.
pub fn default_bus() -> Option<Bus> {
    match std::env::var("DEALCRAFT_BUS") {
        Ok(v) if v.trim().eq_ignore_ascii_case("off") => None,
        _ => Some(Bus::new(Bus::default_root())),
    }
}

fn day(d: Option<chrono::NaiveDate>) -> Value {
    d.map(|d| json!(d.format("%Y-%m-%d").to_string()))
        .unwrap_or(Value::Null)
}

/// Emit one event; the result is what goes under `"bus"`.
fn emit(ctx: &Ctx, target: &str, kind: &str, payload: Value) -> Value {
    match &ctx.bus {
        None => json!("off"),
        Some(b) => match b.emit(APP, target, kind, payload) {
            Ok(ev) => json!({ target: ev.id }),
            Err(e) => json!({ "error": format!("{target}: {e}") }),
        },
    }
}

fn with_bus(mut v: Value, bus: Value) -> Value {
    if let Some(o) = v.as_object_mut() {
        o.insert("bus".into(), bus);
    }
    v
}

fn deal_parties(ctx: &Ctx, d: &Deal) -> R<Value> {
    let org = d
        .org_id
        .map(|o| ctx.crm.org_get(o))
        .transpose()
        .map_err(err)?;
    let contact = d
        .contact_id
        .map(|c| ctx.crm.contact_get(c))
        .transpose()
        .map_err(err)?;
    let (name, _) = customer(ctx, d)?;
    Ok(json!({
        "org": name,
        "org_domain": org.and_then(|o| o.domain),
        "contact_name": contact.as_ref().map(|c| c.full_name()),
        "contact_email": contact.and_then(|c| c.email),
    }))
}

/// After `deal_win`: deal.won to gaincraft.
pub(crate) fn after_win(ctx: &Ctx, d: &Deal) -> R<Value> {
    let mut p = deal_parties(ctx, d)?;
    if let Some(o) = p.as_object_mut() {
        o.insert("deal_id".into(), json!(d.id));
        o.insert("title".into(), json!(d.title));
        o.insert("value_cents".into(), json!(d.value_cents));
        o.insert("currency".into(), json!(d.currency));
        o.insert("recurring_months".into(), json!(d.recurring_months));
        o.insert("closed_on".into(), day(d.closed_on));
        o.insert("owner".into(), json!(d.owner));
    }
    let v = to_json(d)?;
    Ok(with_bus(v, emit(ctx, "gaincraft", "deal.won", p)))
}

/// After an accepted quote: quote.accepted to billcraft.
pub(crate) fn after_quote_accepted(ctx: &Ctx, q: &Quote) -> R<Value> {
    let d = ctx.crm.deal_get(q.deal_id).map_err(err)?;
    let (cust, email) = customer(ctx, &d)?;
    let t = &q.totals;
    let p = json!({
        "quote_number": q.number,
        "revision": q.revision,
        "deal_id": q.deal_id,
        "customer": cust,
        "customer_email": email,
        "currency": q.currency,
        "discount_bp": q.discount_bp,
        "lines": q.lines.iter().map(|l| json!({
            "description": l.description,
            "qty_milli": l.qty_milli,
            "unit_cents": l.unit_cents,
            "vat_pct": l.vat_pct,
        })).collect::<Vec<_>>(),
        "net_cents": t.net_cents - t.discount_cents,
        "vat_cents": t.vat_cents,
        "gross_cents": t.gross_cents,
    });
    Ok(with_bus(
        to_json(q)?,
        emit(ctx, "billcraft", "quote.accepted", p),
    ))
}

/// After `deal_activity_add`: task.requested to taskcraft when the
/// activity is a task on a deal whose pipeline opted in.
pub(crate) fn after_activity(ctx: &Ctx, act: &Activity) -> R<Value> {
    let v = to_json(act)?;
    if act.kind != ActivityKind::Task {
        return Ok(v);
    }
    let Some(deal_id) = act.deal_id else {
        return Ok(v);
    };
    let d = ctx.crm.deal_get(deal_id).map_err(err)?;
    if !ctx.crm.pipeline_get(d.pipeline_id).map_err(err)?.send_tasks {
        return Ok(v);
    }
    let mut description = format!("Deal #{deal_id}: {}", d.title);
    if !act.notes.trim().is_empty() {
        description.push_str("\n\n");
        description.push_str(act.notes.trim());
    }
    let p = json!({
        "title": act.subject,
        "description": description,
        "due_date": day(act.due_date),
        "labels": ["dealcraft", format!("deal-{deal_id}")],
    });
    Ok(with_bus(v, emit(ctx, "taskcraft", "task.requested", p)))
}

/// `deal_contract_request`: contract.requested to contractcraft, and a note
/// on the deal.
fn contract_request(ctx: &mut Ctx, a: &Value) -> R<Value> {
    if ctx.bus.is_none() {
        return Err(
            "the craft bus is off (DEALCRAFT_BUS=off); contractcraft cannot be reached".into(),
        );
    }
    let d = ctx.crm.deal_get(req_i64(a, "id")?).map_err(err)?;
    if d.status == DealStatus::Lost {
        return Err(format!("deal {} is lost; reopen it first", d.id));
    }
    let quote = opt_i64(a, "quote_id")?
        .map(|q| ctx.crm.quote_get(q, ctx.today()))
        .transpose()
        .map_err(err)?;
    if quote.as_ref().is_some_and(|q| q.deal_id != d.id) {
        return Err("that quote belongs to another deal".into());
    }
    let term = opt_i64(a, "term_months")?;
    if term.is_some_and(|t| !(1..=120).contains(&t)) {
        return Err("term_months must be 1 to 120".into());
    }
    let parties = deal_parties(ctx, &d)?;
    let value = quote
        .as_ref()
        .map(|q| q.totals.net_cents - q.totals.discount_cents)
        .unwrap_or(d.value_cents);
    let p = json!({
        "deal_id": d.id,
        "title": d.title,
        "counterparty": parties["org"],
        "counterparty_email": parties["contact_email"],
        "value_cents": value,
        "annual_value_cents": d.recurring_months.map(|m| value.saturating_mul(12) / m.max(1)),
        "currency": d.currency,
        "term_months": term.or(d.recurring_months.map(|_| 12)),
        "quote_number": quote.as_ref().map(|q| q.number.clone()),
    });
    let bus = emit(ctx, "contractcraft", "contract.requested", p);
    if bus.get("error").is_none() {
        let actor = ctx.actor.clone();
        ctx.crm
            .activity_add(
                &NewActivity {
                    kind: ActivityKind::Note,
                    subject: "Contract requested from contractcraft".into(),
                    deal_id: Some(d.id),
                    ..Default::default()
                },
                &actor,
            )
            .map_err(err)?;
    }
    Ok(json!({ "deal_id": d.id, "bus": bus }))
}

fn field<'a>(p: &'a Value, keys: &[&str]) -> Option<&'a str> {
    let f = p.get("fields").filter(|f| f.is_object()).unwrap_or(p);
    keys.iter()
        .find_map(|k| f.get(*k).and_then(Value::as_str))
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn apply_form(c: &mut Crm, source: &str, p: &Value) -> dealcraft_store::Result<String> {
    let form = p.get("form").and_then(Value::as_str).unwrap_or("web");
    let name = field(p, &["name", "person_name"]);
    let consent = p
        .get("consent")
        .or_else(|| p.get("fields").and_then(|f| f.get("consent")))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let lead = NewLead {
        title: match name {
            Some(n) => format!("Web form {form}: {n}"),
            None => format!("Web form {form}"),
        },
        person_name: name.map(str::to_string),
        org_name: field(p, &["company", "org_name", "organization"]).map(str::to_string),
        email: field(p, &["email"]).map(str::to_string),
        phone: field(p, &["phone"]).map(str::to_string),
        source: format!("web form {form}").chars().take(80).collect(),
        lawful_basis: if consent {
            LawfulBasis::Consent
        } else {
            LawfulBasis::LegitimateInterest
        },
        notes: field(p, &["message", "notes"]).unwrap_or("").to_string(),
        ..Default::default()
    };
    let l = c.lead_add(&lead, &format!("bus:{source}"))?;
    Ok(format!("lead {}", l.id))
}

fn apply_account(
    c: &mut Crm,
    source: &str,
    kind: &str,
    p: &Value,
) -> dealcraft_store::Result<String> {
    let actor = format!("bus:{source}");
    let account = p
        .get("account")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| dealcraft_store::CrmError::Invalid("account is required".into()))?;
    let lower = account.to_lowercase();
    let org = match c
        .org_find(account)?
        .into_iter()
        .find(|o| o.name.to_lowercase() == lower)
    {
        Some(o) => o,
        None => c.org_add(
            &NewOrg {
                name: account.to_string(),
                ..Default::default()
            },
            &actor,
        )?,
    };
    let expected_close = match p.get("due").and_then(Value::as_str) {
        Some(s) => Some(parse_date(s).map_err(dealcraft_store::CrmError::Invalid)?),
        None => None,
    };
    let label = if kind == "renewal.due" {
        "Renewal"
    } else {
        "Expansion"
    };
    let d = c.deal_add(
        &NewDeal {
            title: format!("{label}: {}", org.name),
            org_id: Some(org.id),
            value_cents: p.get("value_cents").and_then(Value::as_i64).unwrap_or(0),
            expected_close,
            owner: org.owner.clone(),
            ..Default::default()
        },
        &actor,
    )?;
    if let Some(note) = p
        .get("note")
        .and_then(Value::as_str)
        .filter(|n| !n.trim().is_empty())
    {
        c.activity_add(
            &NewActivity {
                kind: ActivityKind::Note,
                subject: note.trim().chars().take(200).collect(),
                deal_id: Some(d.id),
                ..Default::default()
            },
            &actor,
        )?;
    }
    Ok(format!("deal {}", d.id))
}

fn drain(ctx: &mut Ctx) -> R<Value> {
    let Some(bus) = ctx.bus.as_ref() else {
        return Ok(json!({ "applied": [], "rejected": [], "bus": "off" }));
    };
    let events = bus.pending(APP).map_err(|e| e.to_string())?;
    let (mut applied, mut rejected) = (Vec::new(), Vec::new());
    for ev in events {
        let kind = ev.kind.clone();
        let src = ev.source.clone();
        let outcome = match kind.as_str() {
            "form.submitted" => ctx
                .crm
                .once_per_event(&ev.id, &kind, |c| apply_form(c, &src, &ev.payload)),
            "renewal.due" | "expansion.requested" => ctx.crm.once_per_event(&ev.id, &kind, |c| {
                apply_account(c, &src, &kind, &ev.payload)
            }),
            other => Err(dealcraft_store::CrmError::Invalid(format!(
                "dealcraft does not handle event kind {other}"
            ))),
        };
        let bus = ctx.bus.as_ref().ok_or("bus vanished")?;
        match outcome {
            Ok(r) => {
                bus.ack(APP, &ev.id).map_err(|e| e.to_string())?;
                let result = r.unwrap_or_else(|| "already applied".into());
                applied.push(json!({ "event": ev.id, "kind": kind, "result": result }));
            }
            Err(e) => {
                let msg = err(e);
                bus.reject(APP, &ev.id, &msg).map_err(|e| e.to_string())?;
                rejected.push(json!({ "event": ev.id, "kind": kind, "error": msg }));
            }
        }
    }
    Ok(json!({ "applied": applied, "rejected": rejected }))
}

fn outbox(ctx: &Ctx, a: &Value) -> R<Value> {
    let Some(bus) = &ctx.bus else {
        return Ok(json!([]));
    };
    let limit = usize::try_from(opt_i64(a, "limit")?.unwrap_or(50).clamp(1, 500)).unwrap_or(50);
    let rows = bus.outgoing(APP, limit).map_err(|e| e.to_string())?;
    Ok(Value::Array(
        rows.into_iter()
            .map(|(ev, state)| {
                let mut m = Map::new();
                m.insert("id".into(), json!(ev.id));
                m.insert("kind".into(), json!(ev.kind));
                m.insert("target".into(), json!(ev.target));
                m.insert("created".into(), json!(ev.created));
                m.insert("state".into(), json!(state));
                m.insert("error".into(), json!(ev.error));
                Value::Object(m)
            })
            .collect(),
    ))
}

/// Dispatch for the bus tools.
pub(crate) fn call(ctx: &mut Ctx, name: &str, a: &Value) -> R<Value> {
    match name {
        "deal_contract_request" => contract_request(ctx, a),
        "deal_inbox_drain" => drain(ctx),
        "deal_outbox_list" => outbox(ctx, a),
        "deal_pipeline_send_tasks" => {
            let on = a
                .get("on")
                .and_then(Value::as_bool)
                .ok_or("on is required (true or false)")?;
            let actor = ctx.actor.clone();
            to_json(
                &ctx.crm
                    .pipeline_set_send_tasks(req_i64(a, "id")?, on, &actor)
                    .map_err(err)?,
            )
        }
        other => Err(format!("unknown tool {other}")),
    }
}
