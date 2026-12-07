//! Tools for quotes and the company settings printed on them.

use super::{
    err, opt_i64, opt_str, parse_date, parse_decimal, parse_money, patch_date, req_i64, req_str,
    to_json, Ctx, R,
};
use crate::quote_doc::{self, Parties};
use dealcraft_store::{Deal, NewQuoteLine, Quote};
use serde_json::{json, Value};
use std::path::PathBuf;

/// Default validity of a new quote.
pub const VALID_DAYS: i64 = 30;

/// Customer name and e-mail for a deal: organization, else contact, else title.
pub(crate) fn customer(ctx: &Ctx, d: &Deal) -> R<(String, Option<String>)> {
    let contact = d
        .contact_id
        .map(|c| ctx.crm.contact_get(c))
        .transpose()
        .map_err(err)?;
    let email = contact.as_ref().and_then(|c| c.email.clone());
    if let Some(o) = d.org_id {
        return Ok((ctx.crm.org_get(o).map_err(err)?.name, email));
    }
    if let Some(c) = &contact {
        return Ok((c.full_name(), email));
    }
    Ok((d.title.clone(), email))
}

pub(crate) fn company(ctx: &Ctx) -> R<Value> {
    let g = |k: &str| ctx.crm.setting_get(k).map_err(err);
    Ok(json!({
        "name": g("company.name")?,
        "address": g("company.address")?,
        "vat_id": g("company.vat_id")?,
        "email": g("company.email")?,
    }))
}

/// A number given as JSON number or DE string, with `places` decimals.
fn decimal_arg(a: &Value, k: &str, places: u32) -> R<Option<i64>> {
    match a.get(k) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => parse_decimal(s, places).map(Some),
        Some(Value::Number(n)) => {
            let f = n.as_f64().ok_or_else(|| format!("{k} is not a number"))?;
            if !(0.0..1e12).contains(&f) {
                return Err(format!("{k} must be 0 or more"));
            }
            #[allow(clippy::cast_possible_truncation)]
            Ok(Some((f * 10_f64.powi(places as i32)).round() as i64))
        }
        Some(_) => Err(format!("{k} must be a number or a string like \"1,5\"")),
    }
}

fn show(ctx: &Ctx, q: &Quote) -> R<Value> {
    let d = ctx.crm.deal_get(q.deal_id).map_err(err)?;
    let (cust, email) = customer(ctx, &d)?;
    let mut v = to_json(q)?;
    v["customer"] = json!(cust);
    v["customer_email"] = json!(email);
    v["deal_title"] = json!(d.title);
    Ok(v)
}

fn render(ctx: &Ctx, q: &Quote, a: &Value) -> R<Value> {
    let dir = PathBuf::from(req_str(a, "out_dir")?);
    let format = opt_str(a, "format").unwrap_or_else(|| "pdf".into());
    if format != "pdf" && format != "typ" {
        return Err("format must be pdf or typ".into());
    }
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let d = ctx.crm.deal_get(q.deal_id).map_err(err)?;
    let (cust, _) = customer(ctx, &d)?;
    let seller = ctx.crm.setting_get("company.name").map_err(err)?;
    let address = ctx.crm.setting_get("company.address").map_err(err)?;
    let vat_id = ctx.crm.setting_get("company.vat_id").map_err(err)?;
    let parties = Parties {
        seller: seller.as_deref().unwrap_or("dealcraft"),
        seller_address: address.as_deref(),
        seller_vat_id: vat_id.as_deref(),
        customer: &cust,
        deal_title: &d.title,
    };
    let issued = q.sent_on.unwrap_or_else(|| ctx.today());
    let stem = format!("{}-r{}", q.number, q.revision);
    let typ = dir.join(format!("{stem}.typ"));
    std::fs::write(&typ, quote_doc::to_typst(q, &parties, issued))
        .map_err(|e| format!("{}: {e}", typ.display()))?;
    let pdf = if format == "pdf" {
        let out = dir.join(format!("{stem}.pdf"));
        quote_doc::compile_pdf(&typ, &out)?;
        Some(out.display().to_string())
    } else {
        None
    };
    Ok(json!({ "typ": typ.display().to_string(), "pdf": pdf }))
}

/// Dispatch for `deal_quote_*` and `deal_company_*`.
pub(crate) fn call(ctx: &mut Ctx, name: &str, a: &Value) -> R<Value> {
    let actor = ctx.actor.clone();
    let today = ctx.today();
    let id = || req_i64(a, "id");
    let version = || req_i64(a, "version");
    match name {
        "deal_quote_list" => to_json(
            &ctx.crm
                .quote_list(opt_i64(a, "deal_id")?, today)
                .map_err(err)?,
        ),
        "deal_quote_show" => show(ctx, &ctx.crm.quote_get(id()?, today).map_err(err)?),
        "deal_quote_create" => {
            let valid = match opt_str(a, "valid_until") {
                Some(s) => parse_date(&s)?,
                None => today + chrono::Duration::days(VALID_DAYS),
            };
            to_json(
                &ctx.crm
                    .quote_create(req_i64(a, "deal_id")?, Some(valid), today, &actor)
                    .map_err(err)?,
            )
        }
        "deal_quote_line_add" => {
            let line = NewQuoteLine {
                description: req_str(a, "description")?.to_string(),
                qty_milli: decimal_arg(a, "qty", 3)?.unwrap_or(1000),
                unit_cents: parse_money(req_str(a, "unit_price")?)?,
                vat_pct: opt_i64(a, "vat")?.unwrap_or(20),
            };
            to_json(
                &ctx.crm
                    .quote_line_add(id()?, &line, version()?, &actor)
                    .map_err(err)?,
            )
        }
        "deal_quote_line_remove" => to_json(
            &ctx.crm
                .quote_line_remove(id()?, req_i64(a, "line_id")?, version()?, &actor)
                .map_err(err)?,
        ),
        "deal_quote_update" => {
            let disc = decimal_arg(a, "discount_pct", 2)?;
            to_json(
                &ctx.crm
                    .quote_set(
                        id()?,
                        disc,
                        patch_date(a, "valid_until")?,
                        opt_str(a, "notes"),
                        version()?,
                        &actor,
                    )
                    .map_err(err)?,
            )
        }
        "deal_quote_send" => to_json(
            &ctx.crm
                .quote_send(id()?, today, version()?, &actor)
                .map_err(err)?,
        ),
        "deal_quote_accept" | "deal_quote_reject" => {
            let accepted = name == "deal_quote_accept";
            let q = ctx
                .crm
                .quote_decide(id()?, accepted, today, version()?, &actor)
                .map_err(err)?;
            if accepted {
                crate::bus::after_quote_accepted(ctx, &q)
            } else {
                to_json(&q)
            }
        }
        "deal_quote_revise" => to_json(&ctx.crm.quote_revise(id()?, today, &actor).map_err(err)?),
        "deal_quote_render" => {
            let q = ctx.crm.quote_get(id()?, today).map_err(err)?;
            render(ctx, &q, a)
        }
        "deal_company_show" => company(ctx),
        "deal_company_set" => {
            for (arg, key) in [
                ("name", "company.name"),
                ("address", "company.address"),
                ("vat_id", "company.vat_id"),
                ("email", "company.email"),
            ] {
                if let Some(v) = a.get(arg) {
                    let v = match v {
                        Value::Null => None,
                        Value::String(s) => Some(s.as_str()),
                        _ => return Err(format!("{arg} must be a string or null")),
                    };
                    ctx.crm.setting_set(key, v, &actor).map_err(err)?;
                }
            }
            company(ctx)
        }
        other => Err(format!("unknown tool {other}")),
    }
}
