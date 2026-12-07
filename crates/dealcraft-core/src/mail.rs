//! Mail: log .eml files and maildirs against contacts, and write .eml
//! drafts. dealcraft never sends mail; a draft is opened in the mail
//! program (`X-Unsent: 1` makes Outlook open it as an editable draft).

use super::{err, opt_i64, opt_str, req_i64, req_str, to_json, Ctx, R};
use crate::quote_doc;
use crate::quote_tools::customer;
use dealcraft_store::{MailIn, MailLogged};
use mail_builder::headers::raw::Raw;
use mail_builder::MessageBuilder;
use mail_parser::MessageParser;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// At most this many files per ingest call.
pub const MAX_FILES: usize = 5000;
/// Larger files are skipped as failed.
pub const MAX_BYTES: u64 = 25 * 1024 * 1024;

/// Stable 64-bit FNV-1a (a message without Message-ID still dedupes).
fn fnv1a(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// Files to read: a single file, a maildir (`cur` and `new`), or the
/// `.eml` files of a folder.
fn files_of(path: &Path) -> R<Vec<PathBuf>> {
    if path.is_file() {
        return Ok(vec![path.to_path_buf()]);
    }
    if !path.is_dir() {
        return Err(format!("{} does not exist", path.display()));
    }
    let list = |dir: &Path, only_eml: bool| -> R<Vec<PathBuf>> {
        let mut out = Vec::new();
        for e in std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
            let p = e.map_err(|e| e.to_string())?.path();
            let is_eml = p.extension().is_some_and(|x| x.eq_ignore_ascii_case("eml"));
            if p.is_file() && (!only_eml || is_eml) {
                out.push(p);
            }
        }
        Ok(out)
    };
    let (cur, new) = (path.join("cur"), path.join("new"));
    let mut files = if cur.is_dir() || new.is_dir() {
        let mut v = Vec::new();
        for d in [cur, new] {
            if d.is_dir() {
                v.extend(list(&d, false)?);
            }
        }
        v
    } else {
        list(path, true)?
    };
    files.sort();
    files.truncate(MAX_FILES);
    Ok(files)
}

fn header_fields(raw: &[u8], path: &Path) -> Result<MailIn, String> {
    if raw.iter().all(u8::is_ascii_whitespace) {
        return Err("empty file".into());
    }
    let msg = MessageParser::default()
        .parse(raw)
        .ok_or("not an e-mail message")?;
    let addrs = |a: Option<mail_parser::AddressList<'_>>| -> Vec<String> {
        a.map(|a| {
            a.mailboxes()
                .filter_map(|x| x.address().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
    };
    let from = addrs(msg.from()).into_iter().next().unwrap_or_default();
    let mut to = addrs(msg.to());
    to.extend(addrs(msg.cc()));
    if from.is_empty() && to.is_empty() {
        return Err("no From or To address".into());
    }
    let message_id = msg
        .message_id()
        .map(|m| format!("<{}>", m.trim_matches(|c| c == '<' || c == '>')))
        .unwrap_or_else(|| format!("<dealcraft-{:016x}@local>", fnv1a(raw)));
    Ok(MailIn {
        message_id,
        at: msg.date().map(|d| d.to_rfc3339()).unwrap_or_default(),
        from,
        to,
        subject: msg.subject().unwrap_or("").to_string(),
        path: Some(path.display().to_string()),
    })
}

fn ingest(ctx: &mut Ctx, a: &Value) -> R<Value> {
    let path = PathBuf::from(req_str(a, "path")?);
    let actor = ctx.actor.clone();
    let (mut logged, mut duplicates, mut unmatched) = (0, 0, 0);
    let mut failed = Vec::new();
    for f in files_of(&path)? {
        let fail = |e: String| json!({ "file": f.display().to_string(), "error": e });
        let size = std::fs::metadata(&f).map(|m| m.len()).unwrap_or(0);
        if size > MAX_BYTES {
            failed.push(fail(format!("larger than {} MB", MAX_BYTES / 1024 / 1024)));
            continue;
        }
        let raw = match std::fs::read(&f) {
            Ok(r) => r,
            Err(e) => {
                failed.push(fail(e.to_string()));
                continue;
            }
        };
        let m = match header_fields(&raw, &f) {
            Ok(m) => m,
            Err(e) => {
                failed.push(fail(e));
                continue;
            }
        };
        match ctx.crm.mail_log(&m, &actor) {
            Ok(MailLogged::Logged { .. }) => logged += 1,
            Ok(MailLogged::Duplicate) => duplicates += 1,
            Ok(MailLogged::Unmatched) => unmatched += 1,
            Err(e) => failed.push(fail(err(e))),
        }
    }
    Ok(
        json!({ "logged": logged, "duplicates": duplicates, "unmatched": unmatched, "failed": failed }),
    )
}

fn slug(s: &str) -> String {
    let mut out: String = s
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '-' })
        .collect::<String>()
        .split('-')
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    out = out.chars().take(60).collect();
    if out.is_empty() {
        "draft".into()
    } else {
        out
    }
}

/// Write one draft; returns its path. Never overwrites a file.
fn write_draft(
    ctx: &Ctx,
    to: (&str, &str),
    subject: &str,
    body: &str,
    out_dir: &Path,
    attach: Option<&Path>,
) -> R<PathBuf> {
    std::fs::create_dir_all(out_dir).map_err(|e| format!("{}: {e}", out_dir.display()))?;
    let seller = ctx.crm.setting_get("company.name").map_err(err)?;
    let sender = ctx.crm.setting_get("company.email").map_err(err)?;
    let mut b = MessageBuilder::new()
        .to(to)
        .subject(subject)
        .header("X-Unsent", Raw::new("1"))
        .text_body(body);
    if let Some(addr) = sender.as_deref() {
        b = b.from((seller.as_deref().unwrap_or(""), addr));
    }
    if let Some(p) = attach {
        let bytes = std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))?;
        let name = p
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "attachment".into());
        let ctype = if name.to_lowercase().ends_with(".pdf") {
            "application/pdf"
        } else {
            "application/octet-stream"
        };
        b = b.attachment(ctype, name, bytes);
    }
    let data = b.write_to_vec().map_err(|e| e.to_string())?;
    let stem = format!("{}-{}", ctx.today().format("%Y-%m-%d"), slug(subject));
    let mut path = out_dir.join(format!("{stem}.eml"));
    let mut n = 2;
    while path.exists() {
        path = out_dir.join(format!("{stem}-{n}.eml"));
        n += 1;
    }
    std::fs::write(&path, data).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(path)
}

fn contact_address(ctx: &Ctx, contact_id: i64) -> R<(String, String)> {
    let c = ctx.crm.contact_get(contact_id).map_err(err)?;
    let email = c
        .email
        .clone()
        .ok_or_else(|| format!("{} has no e-mail address", c.full_name()))?;
    Ok((c.full_name(), email))
}

/// Dispatch for `deal_mail_*` and `deal_quote_mail_draft`.
pub(crate) fn call(ctx: &mut Ctx, name: &str, a: &Value) -> R<Value> {
    match name {
        "deal_mail_ingest" => ingest(ctx, a),
        "deal_mail_list" => to_json(
            &ctx.crm
                .mail_list(opt_i64(a, "contact_id")?, opt_i64(a, "deal_id")?)
                .map_err(err)?,
        ),
        "deal_mail_draft" => {
            let (who, addr) = contact_address(ctx, req_i64(a, "contact_id")?)?;
            let attach = opt_str(a, "attach").map(PathBuf::from);
            let p = write_draft(
                ctx,
                (&who, &addr),
                req_str(a, "subject")?,
                req_str(a, "body")?,
                Path::new(req_str(a, "out_dir")?),
                attach.as_deref(),
            )?;
            Ok(json!({ "path": p.display().to_string() }))
        }
        "deal_quote_mail_draft" => {
            let q = ctx
                .crm
                .quote_get(req_i64(a, "id")?, ctx.today())
                .map_err(err)?;
            let d = ctx.crm.deal_get(q.deal_id).map_err(err)?;
            let contact = d
                .contact_id
                .ok_or("the deal has no contact person to address")?;
            let (who, addr) = contact_address(ctx, contact)?;
            let (cust, _) = customer(ctx, &d)?;
            let out_dir = PathBuf::from(req_str(a, "out_dir")?);
            let attach = match opt_str(a, "attach") {
                Some(p) => Some(PathBuf::from(p)),
                None => {
                    let pdf = out_dir.join(format!("{}-r{}.pdf", q.number, q.revision));
                    pdf.exists().then_some(pdf)
                }
            };
            let seller = ctx
                .crm
                .setting_get("company.name")
                .map_err(err)?
                .unwrap_or_default();
            let valid = q
                .valid_until
                .map(|v| format!(", gültig bis {}", v.format("%d.%m.%Y")))
                .unwrap_or_default();
            let body = format!(
                "Guten Tag {who},\n\nanbei unser Angebot {} für {cust} zu \"{}\" über {} {} brutto{valid}.\n\nMit freundlichen Grüßen\n{seller}\n",
                q.number,
                d.title,
                quote_doc::money(q.totals.gross_cents),
                q.currency,
            );
            let p = write_draft(
                ctx,
                (&who, &addr),
                &format!("Angebot {}", q.number),
                &body,
                &out_dir,
                attach.as_deref(),
            )?;
            Ok(
                json!({ "path": p.display().to_string(), "attached": attach.map(|p| p.display().to_string()) }),
            )
        }
        other => Err(format!("unknown tool {other}")),
    }
}
