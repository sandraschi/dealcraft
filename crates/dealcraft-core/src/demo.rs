//! DEMO data for an empty database: mock names, `.example` domains, the same
//! organizations as the gaincraft demo where they overlap.

use crate::{call_tool, Ctx};
use serde_json::{json, Value};

fn call(ctx: &mut Ctx, name: &str, a: Value) -> Result<Value, String> {
    call_tool(ctx, name, &a)
}

fn id(v: &Value) -> Result<i64, String> {
    v["id"]
        .as_i64()
        .ok_or_else(|| format!("demo: no id in {v}"))
}

fn is_empty(ctx: &Ctx) -> Result<bool, String> {
    let c = &ctx.crm;
    let e = |e: dealcraft_store::CrmError| e.to_string();
    Ok(c.org_list().map_err(e)?.is_empty()
        && c.contact_list(None).map_err(e)?.is_empty()
        && c.lead_list(None, None).map_err(e)?.is_empty()
        && c.deal_list(&Default::default()).map_err(e)?.is_empty())
}

pub fn demo_seed(ctx: &mut Ctx) -> Result<Value, String> {
    if !is_empty(ctx)? {
        return Err("demo seed only runs on an empty database (not empty)".into());
    }
    let actor = std::mem::replace(&mut ctx.actor, "agent:demo-seed".into());
    let r = seed(ctx);
    ctx.actor = actor;
    r
}

fn seed(ctx: &mut Ctx) -> Result<Value, String> {
    for (h, d) in [
        ("joe.mocky", "Joe Mocky (DEMO)"),
        ("hannes.mockinger", "Hannes Mockinger (DEMO)"),
    ] {
        call(
            ctx,
            "deal_owner_upsert",
            json!({ "handle": h, "display": d }),
        )?;
    }
    let orgs = [
        (
            "Mock Software GmbH (DEMO)",
            "mock-software.example",
            "joe.mocky",
        ),
        (
            "Mockingbird Inc. (DEMO)",
            "mockingbird.example",
            "hannes.mockinger",
        ),
        (
            "Hannes Mockinger e.U. (DEMO)",
            "mockinger.example",
            "joe.mocky",
        ),
        (
            "Mocky Consulting OG (DEMO)",
            "mocky-consulting.example",
            "hannes.mockinger",
        ),
    ];
    let mut org_ids = Vec::new();
    for (n, d, o) in orgs {
        org_ids.push(id(&call(
            ctx,
            "deal_org_add",
            json!({ "name": n, "domain": d, "owner": o, "notes": "DEMO" }),
        )?)?);
    }
    let people = [
        ("Anna", "Mockinger", "anna@mockingbird.example", "CTO"),
        ("Max", "Mockl", "max@mock-software.example", "CEO"),
        (
            "Eva",
            "Mockova",
            "eva@mocky-consulting.example",
            "Head of Sales",
        ),
    ];
    let mut contact_ids = Vec::new();
    for (f, l, e, r) in people {
        contact_ids.push(id(&call(
            ctx,
            "deal_contact_add",
            json!({ "first_name": f, "last_name": l, "email": e, "role": r, "source": "DEMO", "lawful_basis": "contract" }),
        )?)?);
    }
    let stages: Vec<i64> = call(ctx, "deal_pipeline_list", json!({}))?[0]["stages"]
        .as_array()
        .map(|a| a.iter().filter_map(|s| s["id"].as_i64()).collect())
        .unwrap_or_default();
    let stage = |i: usize| stages.get(i).copied().unwrap_or(0);
    let deals = [
        (
            "Annual licence renewal (DEMO)",
            "9.600,00",
            0usize,
            2usize,
            "hannes.mockinger",
            Some(12),
        ),
        (
            "Onboarding package (DEMO)",
            "4.500,00",
            1,
            1,
            "joe.mocky",
            None,
        ),
        (
            "Website relaunch (DEMO)",
            "18.000,00",
            2,
            3,
            "joe.mocky",
            None,
        ),
        (
            "Support retainer (DEMO)",
            "1.200,00",
            3,
            0,
            "hannes.mockinger",
            Some(1),
        ),
        (
            "US pilot (DEMO)",
            "5.000,00",
            0,
            2,
            "hannes.mockinger",
            None,
        ),
    ];
    let mut deal_ids = Vec::new();
    // Contacts sit at the organization with their e-mail domain.
    let contact_of_org = |org: usize| match org {
        0 => contact_ids.get(1),
        1 => contact_ids.first(),
        3 => contact_ids.get(2),
        _ => None,
    };
    for (t, v, org, st, owner, rec) in deals {
        let currency = if t.starts_with("US") { "USD" } else { "EUR" };
        let d = call(
            ctx,
            "deal_add",
            json!({
                "title": t, "value": v, "currency": currency, "org_id": org_ids.get(org), "stage_id": stage(st),
                "owner": owner, "recurring_months": rec, "expected_close": "31.03.2027",
                "contact_id": contact_of_org(org),
            }),
        )?;
        deal_ids.push(id(&d)?);
    }
    let today = ctx.today();
    let fmt = |days: i64| {
        (today + chrono::Duration::days(days))
            .format("%d.%m.%Y")
            .to_string()
    };
    let acts = [
        (
            "call",
            "Follow up on proposal (DEMO)",
            -2i64,
            2usize,
            "joe.mocky",
        ),
        (
            "meeting",
            "Demo with the CTO (DEMO)",
            0,
            0,
            "hannes.mockinger",
        ),
        ("task", "Send onboarding offer (DEMO)", 3, 1, "joe.mocky"),
    ];
    for (k, s, days, deal, owner) in acts {
        call(
            ctx,
            "deal_activity_add",
            json!({ "kind": k, "subject": s, "due": fmt(days), "deal_id": deal_ids.get(deal), "owner": owner }),
        )?;
    }
    let leads = [
        (
            "Inbound: pricing question (DEMO)",
            "Joe Mocky",
            "Mocky Startup (DEMO)",
            "joe@mocky-startup.example",
        ),
        (
            "Trade fair contact (DEMO)",
            "Hanna Mockerl",
            "Mockerl Bau GmbH (DEMO)",
            "hanna@mockerl.example",
        ),
    ];
    for (t, p, o, e) in leads {
        call(
            ctx,
            "deal_lead_add",
            json!({ "title": t, "person_name": p, "org_name": o, "email": e, "source": "DEMO" }),
        )?;
    }
    if ctx
        .crm
        .setting_get("company.name")
        .map_err(|e| e.to_string())?
        .is_none()
    {
        call(
            ctx,
            "deal_company_set",
            json!({ "name": "Mocky Consulting OG (DEMO)", "address": "Musterstra\u{df}e 1\n1090 Wien", "vat_id": "ATU00000000", "email": "office@mocky-consulting.example" }),
        )?;
    }
    let mut quotes = 0;
    if let Some(d) = deal_ids.first() {
        let q = call(ctx, "deal_quote_create", json!({ "deal_id": d }))?;
        let id = q["id"].clone();
        let q = call(
            ctx,
            "deal_quote_line_add",
            json!({ "id": id, "version": q["version"], "description": "Implementation (DEMO)", "qty": "12", "unit_price": "950,00" }),
        )?;
        let q = call(
            ctx,
            "deal_quote_line_add",
            json!({ "id": id, "version": q["version"], "description": "Training day (DEMO)", "qty": "1,5", "unit_price": "1.200,00" }),
        )?;
        call(
            ctx,
            "deal_quote_send",
            json!({ "id": id, "version": q["version"] }),
        )?;
        quotes = 1;
    }
    Ok(json!({
        "quotes": quotes,
        "owners": 2,
        "organizations": org_ids.len(),
        "contacts": contact_ids.len(),
        "deals": deal_ids.len(),
        "activities": 3,
        "leads": 2,
    }))
}
