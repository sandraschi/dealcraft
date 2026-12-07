//! The tool catalog: names, read-only flags and argument schemas.
//! Money is a DE string ("12.500,00"), dates DD.MM.YYYY or YYYY-MM-DD,
//! `version` is the record version you read (stale writes are refused).

use serde_json::{json, Map, Value};

/// (name, json type, required, description)
type Arg = (&'static str, &'static str, bool, &'static str);

pub struct ToolDef {
    pub name: &'static str,
    pub read_only: bool,
    pub description: &'static str,
    pub args: &'static [Arg],
}

const ID: Arg = ("id", "integer", true, "Record id.");
const VERSION: Arg = (
    "version",
    "integer",
    true,
    "Version you read; a newer one means someone else changed it.",
);
const OWNER: Arg = ("owner", "string", false, "Owner handle (salesperson).");
const NOTES: Arg = ("notes", "string", false, "Free notes.");
const SOURCE: Arg = (
    "source",
    "string",
    false,
    "Where the contact came from (max 80 chars).",
);
const BASIS: Arg = (
    "lawful_basis",
    "string",
    false,
    "GDPR basis: legitimate_interest (default), consent or contract.",
);

pub const CATALOG: &[ToolDef] = &[
    ToolDef { name: "deal_status", read_only: true, description: "Overview: open deals, EUR pipeline total and weighted, other-currency count, overdue activities, deals without a next activity, new leads.", args: &[] },
    ToolDef { name: "deal_my_work", read_only: true, description: "One salesperson's day: overdue, today and next-7-days activities, open deals, new leads. Default: the caller.", args: &[OWNER] },
    ToolDef { name: "deal_owner_list", read_only: true, description: "Salespeople (owners) with active flag.", args: &[] },
    ToolDef { name: "deal_owner_upsert", read_only: false, description: "Add a salesperson or rename one.", args: &[("handle", "string", true, "a-z, 0-9, . _ - (max 32)."), ("display", "string", false, "Display name.")] },
    ToolDef { name: "deal_owner_active", read_only: false, description: "Activate or deactivate a salesperson (inactive ones get no round-robin leads).", args: &[("handle", "string", true, "Owner handle."), ("active", "boolean", true, "true or false.")] },
    ToolDef { name: "deal_org_list", read_only: true, description: "Organizations; optional search by name part or exact domain.", args: &[("query", "string", false, "Name part or domain.")] },
    ToolDef { name: "deal_org_show", read_only: true, description: "One organization with its contacts, deals and activities.", args: &[ID] },
    ToolDef { name: "deal_org_add", read_only: false, description: "Add an organization. Domain must be unique.", args: &[("name", "string", true, "Name."), ("domain", "string", false, "Bare domain, e.g. mock.example."), ("phone", "string", false, "Business phone."), OWNER, NOTES] },
    ToolDef { name: "deal_org_update", read_only: false, description: "Change an organization. null clears a field.", args: &[ID, VERSION, ("name", "string", false, "Name."), ("domain", "string", false, "Domain or null."), ("phone", "string", false, "Phone or null."), OWNER, NOTES] },
    ToolDef { name: "deal_contact_list", read_only: true, description: "Contact people, optionally of one organization.", args: &[("org_id", "integer", false, "Organization id.")] },
    ToolDef { name: "deal_contact_show", read_only: true, description: "One contact with organization, deals and activities.", args: &[ID] },
    ToolDef { name: "deal_contact_add", read_only: false, description: "Add a business contact. Linked to the organization with the same e-mail domain when no org_id is given.", args: &[("first_name", "string", false, "First name."), ("last_name", "string", false, "Last name."), ("email", "string", false, "Business e-mail (unique)."), ("phone", "string", false, "Business phone."), ("role", "string", false, "Job title."), ("org_id", "integer", false, "Organization id."), OWNER, SOURCE, BASIS, NOTES] },
    ToolDef { name: "deal_contact_update", read_only: false, description: "Change a contact. null clears a field.", args: &[ID, VERSION, ("first_name", "string", false, "First name."), ("last_name", "string", false, "Last name."), ("email", "string", false, "E-mail or null."), ("phone", "string", false, "Phone or null."), ("role", "string", false, "Role or null."), ("org_id", "integer", false, "Organization id or null."), OWNER, SOURCE, BASIS, NOTES] },
    ToolDef { name: "deal_lead_list", read_only: true, description: "Leads by status (new, qualified, disqualified, converted) and owner.", args: &[("status", "string", false, "Status."), OWNER] },
    ToolDef { name: "deal_lead_show", read_only: true, description: "One lead with its activities.", args: &[ID] },
    ToolDef { name: "deal_lead_add", read_only: false, description: "Capture a lead. Without owner it goes round robin to the next active salesperson.", args: &[("title", "string", true, "What it is about."), ("person_name", "string", false, "Contact person."), ("org_name", "string", false, "Organization."), ("email", "string", false, "E-mail."), ("phone", "string", false, "Phone."), OWNER, SOURCE, BASIS, NOTES] },
    ToolDef { name: "deal_lead_update", read_only: false, description: "Change a lead; status may be set to new or qualified.", args: &[ID, VERSION, ("title", "string", false, "Title."), ("person_name", "string", false, "Person or null."), ("org_name", "string", false, "Organization or null."), ("email", "string", false, "E-mail or null."), ("phone", "string", false, "Phone or null."), ("status", "string", false, "new or qualified."), OWNER, SOURCE, BASIS, NOTES] },
    ToolDef { name: "deal_lead_disqualify", read_only: false, description: "Disqualify a lead with a reason.", args: &[ID, VERSION, ("reason", "string", true, "Why (3-200 chars).")] },
    ToolDef { name: "deal_lead_convert", read_only: false, description: "Turn a lead into organization + contact + deal. Existing organization (by domain or name) and contact (by e-mail) are reused.", args: &[ID, VERSION, ("title", "string", false, "Deal title (default: lead title)."), ("value", "string", false, "Deal value, e.g. 8.000,00."), ("currency", "string", false, "Default EUR."), ("pipeline_id", "integer", false, "Pipeline (default: first)."), ("expected_close", "string", false, "Expected close date.")] },
    ToolDef { name: "deal_pipeline_list", read_only: true, description: "Pipelines with their stages and probabilities.", args: &[] },
    ToolDef { name: "deal_pipeline_add", read_only: false, description: "Add a pipeline with its stages.", args: &[("name", "string", true, "Name."), ("stages", "array", true, "[{name, probability 0-100}] in order.")] },
    ToolDef { name: "deal_stage_add", read_only: false, description: "Add a stage to a pipeline.", args: &[("pipeline_id", "integer", true, "Pipeline."), ("name", "string", true, "Name."), ("probability", "integer", true, "0-100."), ("position", "integer", false, "0 = first; default last.")] },
    ToolDef { name: "deal_stage_update", read_only: false, description: "Rename, re-weight or move a stage.", args: &[ID, ("name", "string", false, "Name."), ("probability", "integer", false, "0-100."), ("position", "integer", false, "New position.")] },
    ToolDef { name: "deal_stage_delete", read_only: false, description: "Delete an empty stage that no deal has passed through (otherwise rename it).", args: &[ID] },
    ToolDef { name: "deal_list", read_only: true, description: "Deals filtered by pipeline, stage, owner, status, organization or contact.", args: &[("pipeline_id", "integer", false, "Pipeline."), ("stage_id", "integer", false, "Stage."), OWNER, ("status", "string", false, "open, won or lost."), ("org_id", "integer", false, "Organization."), ("contact_id", "integer", false, "Contact.")] },
    ToolDef { name: "deal_show", read_only: true, description: "One deal with organization, contact, stage, stage history, activities and next activity.", args: &[ID] },
    ToolDef { name: "deal_board", read_only: true, description: "Pipeline board: open deals per stage with EUR total and weighted value, and which deals have no next activity.", args: &[("pipeline_id", "integer", false, "Pipeline (default: first).")] },
    ToolDef { name: "deal_add", read_only: false, description: "Add a deal. Default owner: the caller; default stage: first stage of the first pipeline.", args: &[("title", "string", true, "Title."), ("value", "string", false, "Value, e.g. 12.500,00."), ("currency", "string", false, "Default EUR."), ("pipeline_id", "integer", false, "Pipeline."), ("stage_id", "integer", false, "Stage."), ("org_id", "integer", false, "Organization."), ("contact_id", "integer", false, "Contact."), ("expected_close", "string", false, "Expected close date."), OWNER, ("recurring_months", "integer", false, "Billing period for recurring revenue (1-120).")] },
    ToolDef { name: "deal_update", read_only: false, description: "Change a deal. null clears a field. commit=true marks it as committed for the forecast.", args: &[ID, VERSION, ("title", "string", false, "Title."), ("value", "string", false, "Value."), ("currency", "string", false, "Currency."), ("org_id", "integer", false, "Organization or null."), ("contact_id", "integer", false, "Contact or null."), ("expected_close", "string", false, "Date or null."), OWNER, ("commit", "boolean", false, "Committed."), ("recurring_months", "integer", false, "Months or null.")] },
    ToolDef { name: "deal_move", read_only: false, description: "Move an open deal to another stage of its pipeline.", args: &[ID, VERSION, ("stage_id", "integer", true, "Target stage.")] },
    ToolDef { name: "deal_win", read_only: false, description: "Mark a deal won.", args: &[ID, VERSION, ("on", "string", false, "Date (default today).")] },
    ToolDef { name: "deal_lose", read_only: false, description: "Mark a deal lost with a reason.", args: &[ID, VERSION, ("reason", "string", true, "Why (3-200 chars)."), ("on", "string", false, "Date (default today).")] },
    ToolDef { name: "deal_reopen", read_only: false, description: "Reopen a won or lost deal.", args: &[ID, VERSION] },
    ToolDef { name: "deal_activity_list", read_only: true, description: "Activities by owner, due window (today, overdue, week, all) and link.", args: &[OWNER, ("due", "string", false, "today, overdue, week or all (default)."), ("include_done", "boolean", false, "Include done ones."), ("deal_id", "integer", false, "Deal."), ("contact_id", "integer", false, "Contact."), ("org_id", "integer", false, "Organization."), ("lead_id", "integer", false, "Lead.")] },
    ToolDef { name: "deal_activity_add", read_only: false, description: "Plan a call, meeting, task or e-mail, or log a note (notes are done at once). Needs a deal, contact, organization or lead. Default owner: the caller.", args: &[("kind", "string", true, "call, meeting, task, email or note."), ("subject", "string", true, "Subject."), ("due", "string", false, "Due date."), ("time", "string", false, "HH:MM."), ("duration_min", "integer", false, "Minutes."), OWNER, ("deal_id", "integer", false, "Deal."), ("contact_id", "integer", false, "Contact."), ("org_id", "integer", false, "Organization."), ("lead_id", "integer", false, "Lead."), NOTES] },
    ToolDef { name: "deal_activity_update", read_only: false, description: "Change an activity. null clears a field.", args: &[ID, VERSION, ("kind", "string", false, "Kind."), ("subject", "string", false, "Subject."), ("due", "string", false, "Date or null."), ("time", "string", false, "HH:MM or null."), ("duration_min", "integer", false, "Minutes or null."), OWNER, NOTES] },
    ToolDef { name: "deal_activity_done", read_only: false, description: "Mark an activity done (or not done with done=false).", args: &[ID, VERSION, ("done", "boolean", false, "Default true.")] },
    ToolDef { name: "deal_reassign", read_only: false, description: "Hand all open leads, open deals and undone activities from one salesperson to another.", args: &[("from", "string", true, "Old owner."), ("to", "string", true, "New owner (active).")] },
    ToolDef { name: "deal_gdpr_export", read_only: true, description: "GDPR Art. 15: everything stored about a contact or a lead, history included.", args: &[("contact", "integer", false, "Contact id."), ("lead", "integer", false, "Lead id.")] },
    ToolDef { name: "deal_gdpr_erase", read_only: false, description: "GDPR Art. 17: erase a contact or lead, their own activities, and their traces in the history. Deals stay with the link cleared. Needs confirm=true.", args: &[("contact", "integer", false, "Contact id."), ("lead", "integer", false, "Lead id."), ("confirm", "boolean", true, "Must be true.")] },
    ToolDef { name: "deal_history", read_only: true, description: "History (change feed) after an event id.", args: &[("since", "integer", false, "Event id (default 0)."), ("limit", "integer", false, "Max rows (default 100, at most 500).")] },
    ToolDef { name: "deal_demo_seed", read_only: false, description: "Fill an empty database with DEMO data (mock names, .example domains).", args: &[] },
    ToolDef { name: "deal_quote_list", read_only: true, description: "Quotes (all or of one deal) with lines and totals; status draft, sent, accepted, rejected, expired (sent and past validity) or superseded.", args: &[(QUOTE_DEAL.0, QUOTE_DEAL.1, false, QUOTE_DEAL.3)] },
    ToolDef { name: "deal_quote_show", read_only: true, description: "One quote with lines, totals per VAT rate, customer and deal title.", args: &[ID] },
    ToolDef { name: "deal_quote_create", read_only: false, description: "New draft quote for a deal, numbered Q-<year>-<NNN>. Valid 30 days unless valid_until is given.", args: &[QUOTE_DEAL, ("valid_until", "string", false, "Valid-until date.")] },
    ToolDef { name: "deal_quote_line_add", read_only: false, description: "Add a line to a draft quote.", args: &[ID, VERSION, ("description", "string", true, "What is offered (max 500 chars)."), ("qty", "string", false, "Quantity, e.g. 2 or 1,5 (default 1)."), ("unit_price", "string", true, "Net unit price, e.g. 1.200,00."), ("vat", "integer", false, "VAT percent: 0, 10, 13 or 20 (default 20).")] },
    ToolDef { name: "deal_quote_line_remove", read_only: false, description: "Remove a line from a draft quote.", args: &[ID, VERSION, ("line_id", "integer", true, "Line id.")] },
    ToolDef { name: "deal_quote_update", read_only: false, description: "Change discount, validity or notes of a draft quote. null clears valid_until.", args: &[ID, VERSION, ("discount_pct", "string", false, "Discount percent on the net, e.g. 5 or 2,5."), ("valid_until", "string", false, "Date or null."), NOTES] },
    ToolDef { name: "deal_quote_send", read_only: false, description: "Mark a draft quote sent (needs a line and a valid-until date not in the past). Nothing is mailed; use deal_quote_mail_draft for an .eml.", args: &[ID, VERSION] },
    ToolDef { name: "deal_quote_accept", read_only: false, description: "Customer accepted a sent quote (refused once expired). Hands it to billcraft for an invoice draft when the bus is on.", args: &[ID, VERSION] },
    ToolDef { name: "deal_quote_reject", read_only: false, description: "Customer rejected a sent quote.", args: &[ID, VERSION] },
    ToolDef { name: "deal_quote_revise", read_only: false, description: "New draft revision of a sent, rejected or expired quote (same number); the old one is superseded.", args: &[ID] },
    ToolDef { name: "deal_quote_render", read_only: false, description: "Write the quote as Typst source and (default) PDF into out_dir. PDF needs the Typst CLI (DEALCRAFT_TYPST or typst on PATH).", args: &[ID, ("out_dir", "string", true, "Folder to write into (created if missing)."), ("format", "string", false, "pdf (default) or typ.")] },
    ToolDef { name: "deal_company_show", read_only: true, description: "Your company as printed on quotes and mail drafts: name, address, VAT id, sender e-mail.", args: &[] },
    ToolDef { name: "deal_company_set", read_only: false, description: "Set your company name, address (multi-line), VAT id and sender e-mail for quotes and drafts. null clears.", args: &[("name", "string", false, "Company name."), ("address", "string", false, "Address lines."), ("vat_id", "string", false, "UID, e.g. ATU12345678."), ("email", "string", false, "From address of drafts.")] },
    ToolDef { name: "deal_mail_ingest", read_only: false, description: "Log e-mails against contacts by address: one .eml file, a folder of .eml files or a maildir (cur and new). Each matched message becomes a done e-mail activity on the contact and its open deal. Duplicates (same Message-ID) are skipped.", args: &[("path", "string", true, "File, folder or maildir.")] },
    ToolDef { name: "deal_mail_list", read_only: true, description: "Logged e-mails, newest first, of a contact or deal.", args: &[("contact_id", "integer", false, "Contact."), ("deal_id", "integer", false, "Deal.")] },
    ToolDef { name: "deal_mail_draft", read_only: false, description: "Write an .eml draft to a contact into out_dir (opens as an unsent draft in Outlook; never sent by dealcraft).", args: &[("contact_id", "integer", true, "Contact with an e-mail."), ("subject", "string", true, "Subject."), ("body", "string", true, "Plain text."), ("out_dir", "string", true, "Folder."), ("attach", "string", false, "File to attach.")] },
    ToolDef { name: "deal_quote_mail_draft", read_only: false, description: "Write an .eml draft offering a quote to the deal's contact. Attaches <number>-r<rev>.pdf from out_dir when present, or the attach file.", args: &[ID, ("out_dir", "string", true, "Folder."), ("attach", "string", false, "File to attach instead.")] },
    ToolDef { name: "deal_contract_request", read_only: false, description: "Ask contractcraft for a contract draft for an open or won deal (over the craft bus); logs a note on the deal.", args: &[ID, ("term_months", "integer", false, "Contract term in months (1-120)."), ("quote_id", "integer", false, "Quote whose net value the contract uses.")] },
    ToolDef { name: "deal_inbox_drain", read_only: false, description: "Apply waiting craft-bus events: formcraft web forms become leads, gaincraft renewals and expansions become deals. Each event is applied once.", args: &[] },
    ToolDef { name: "deal_outbox_list", read_only: true, description: "Hand-overs dealcraft sent (deal.won, quote.accepted, contract.requested, task.requested) with their state at the target: pending, done or failed with the reason.", args: &[("limit", "integer", false, "Max rows (default 50, at most 500).")] },
    ToolDef { name: "deal_pipeline_send_tasks", read_only: false, description: "Turn on or off handing task activities of this pipeline's deals to taskcraft.", args: &[ID, ("on", "boolean", true, "true or false.")] },
];

const QUOTE_DEAL: Arg = ("deal_id", "integer", true, "Deal id.");

pub fn tools() -> Vec<Value> {
    CATALOG
        .iter()
        .map(|t| {
            let mut props = Map::new();
            let mut required = Vec::new();
            for (name, ty, req, desc) in t.args {
                let mut p = json!({ "description": desc });
                if *ty == "array" {
                    p["type"] = json!("array");
                    p["items"] = json!({ "type": "object" });
                } else if *ty == "string" {
                    // Clearable fields also accept null.
                    p["type"] = json!(["string", "null"]);
                } else if *ty == "integer" && !req {
                    p["type"] = json!(["integer", "null"]);
                } else {
                    p["type"] = json!(ty);
                }
                props.insert((*name).to_string(), p);
                if *req {
                    required.push(*name);
                }
            }
            craft_biz::mcp::tool(t.name, t.description, Value::Object(props), &required)
        })
        .collect()
}

pub fn is_read_only(name: &str) -> bool {
    let name = craft_biz::mcp::normalize_tool_name(name);
    CATALOG.iter().any(|t| t.name == name && t.read_only)
}

pub fn is_known(name: &str) -> bool {
    let name = craft_biz::mcp::normalize_tool_name(name);
    CATALOG.iter().any(|t| t.name == name)
}
