//! Leads: capture, round-robin assignment, qualify, disqualify, convert.

use crate::people::{email_domain, norm_email, opt_text, text};
use crate::pipeline::{valid_currency, valid_value};
use crate::{
    invalid, now, record, stale, Contact, Crm, CrmError, Deal, LawfulBasis, NewContact, NewDeal,
    NewOrg, Org, Result,
};
use chrono::NaiveDate;
use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::str::FromStr;

/// Mail providers whose domain says nothing about the organization.
pub const FREE_MAIL_DOMAINS: &[&str] = &[
    "gmail.com",
    "googlemail.com",
    "outlook.com",
    "hotmail.com",
    "live.com",
    "msn.com",
    "yahoo.com",
    "icloud.com",
    "me.com",
    "proton.me",
    "protonmail.com",
    "gmx.at",
    "gmx.net",
    "gmx.de",
    "web.de",
    "aon.at",
    "a1.net",
    "chello.at",
    "t-online.de",
];

pub(crate) fn org_domain_of(email: Option<&str>) -> Option<String> {
    email
        .and_then(email_domain)
        .filter(|d| !FREE_MAIL_DOMAINS.contains(d))
        .map(str::to_string)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LeadStatus {
    New,
    Qualified,
    Disqualified,
    Converted,
}

impl LeadStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            LeadStatus::New => "new",
            LeadStatus::Qualified => "qualified",
            LeadStatus::Disqualified => "disqualified",
            LeadStatus::Converted => "converted",
        }
    }
}

impl FromStr for LeadStatus {
    type Err = CrmError;
    fn from_str(s: &str) -> Result<Self> {
        match s {
            "new" => Ok(LeadStatus::New),
            "qualified" => Ok(LeadStatus::Qualified),
            "disqualified" => Ok(LeadStatus::Disqualified),
            "converted" => Ok(LeadStatus::Converted),
            other => invalid(format!(
                "lead status {other:?}: use new, qualified, disqualified or converted"
            )),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Lead {
    pub id: i64,
    pub title: String,
    pub person_name: Option<String>,
    pub org_name: Option<String>,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub source: String,
    pub lawful_basis: LawfulBasis,
    pub status: LeadStatus,
    pub disqualify_reason: Option<String>,
    pub owner: Option<String>,
    pub converted_deal_id: Option<i64>,
    pub notes: String,
    pub version: i64,
    pub updated_by: String,
}

#[derive(Debug, Clone, Default)]
pub struct NewLead {
    pub title: String,
    pub person_name: Option<String>,
    pub org_name: Option<String>,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub source: String,
    pub lawful_basis: LawfulBasis,
    pub owner: Option<String>,
    pub notes: String,
}

#[derive(Debug, Clone, Default)]
pub struct LeadPatch {
    pub title: Option<String>,
    pub person_name: Option<Option<String>>,
    pub org_name: Option<Option<String>>,
    pub email: Option<Option<String>>,
    pub phone: Option<Option<String>>,
    pub source: Option<String>,
    pub lawful_basis: Option<LawfulBasis>,
    pub owner: Option<Option<String>>,
    pub notes: Option<String>,
    /// Only `New` or `Qualified`; use disqualify / convert for the others.
    pub status: Option<LeadStatus>,
}

#[derive(Debug, Clone, Default)]
pub struct Convert {
    pub deal_title: Option<String>,
    pub value_cents: i64,
    pub currency: Option<String>,
    pub pipeline_id: Option<i64>,
    pub expected_close: Option<NaiveDate>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Converted {
    pub org: Option<Org>,
    pub contact: Option<Contact>,
    pub deal: Deal,
    pub reused_org: bool,
    pub reused_contact: bool,
}

const LEAD_COLS: &str = "id, title, person_name, org_name, email, phone, source, lawful_basis, status, disqualify_reason, owner, converted_deal_id, notes, version, updated_by";

fn lead_row(r: &Row<'_>) -> rusqlite::Result<Lead> {
    let basis: String = r.get(7)?;
    let status: String = r.get(8)?;
    Ok(Lead {
        id: r.get(0)?,
        title: r.get(1)?,
        person_name: r.get(2)?,
        org_name: r.get(3)?,
        email: r.get(4)?,
        phone: r.get(5)?,
        source: r.get(6)?,
        lawful_basis: basis.parse().unwrap_or_default(),
        status: status.parse().unwrap_or(LeadStatus::New),
        disqualify_reason: r.get(9)?,
        owner: r.get(10)?,
        converted_deal_id: r.get(11)?,
        notes: r.get(12)?,
        version: r.get(13)?,
        updated_by: r.get(14)?,
    })
}

/// "Hannes Mockinger" -> ("Hannes", "Mockinger"); split on the last space.
fn split_name(full: &str) -> (String, String) {
    match full.trim().rsplit_once(' ') {
        Some((f, l)) => (f.trim().to_string(), l.trim().to_string()),
        None => (full.trim().to_string(), String::new()),
    }
}

impl Crm {
    /// Next active owner after the last round-robin pick (by handle order).
    fn round_robin_next(&self) -> Result<Option<String>> {
        let last: Option<String> = self
            .conn
            .query_row("SELECT value FROM meta WHERE key = 'rr_last'", [], |r| {
                r.get(0)
            })
            .optional()?;
        let active: Vec<String> = self
            .owner_list()?
            .into_iter()
            .filter(|o| o.active)
            .map(|o| o.handle)
            .collect();
        let next = match &last {
            Some(l) => active
                .iter()
                .find(|h| h.as_str() > l.as_str())
                .or(active.first()),
            None => active.first(),
        };
        Ok(next.cloned())
    }

    pub fn lead_add(&mut self, l: &NewLead, actor: &str) -> Result<Lead> {
        let title = text("lead title", &l.title, 1, 200)?;
        let person = opt_text("person name", l.person_name.as_deref(), 120)?;
        let org = opt_text("organization name", l.org_name.as_deref(), 120)?;
        let email = norm_email(l.email.as_deref())?;
        let phone = opt_text("phone", l.phone.as_deref(), 40)?;
        let source = text("source", &l.source, 0, 80)?;
        let (owner, by_rr) = match self.check_owner(l.owner.as_deref())? {
            Some(o) => (Some(o), false),
            None => (self.round_robin_next()?, true),
        };
        let t = now();
        let tx = self.conn.savepoint()?;
        tx.execute(
            "INSERT INTO leads (title, person_name, org_name, email, phone, source, lawful_basis, owner, notes, updated_by, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?11)",
            params![title, person, org, email, phone, source, l.lawful_basis.as_str(), owner, l.notes, actor, t],
        )?;
        let id = tx.last_insert_rowid();
        if by_rr {
            if let Some(o) = &owner {
                tx.execute(
                    "INSERT INTO meta (key, value) VALUES ('rr_last', ?1) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                    [o],
                )?;
            }
        }
        record(
            &tx,
            actor,
            "lead.added",
            "lead",
            Some(id),
            json!({ "title": title, "person_name": person, "email": email, "owner": owner, "round_robin": by_rr && owner.is_some() }),
        )?;
        tx.commit()?;
        self.lead_get(id)
    }

    fn fresh_lead(&self, id: i64, version: i64) -> Result<Lead> {
        let cur = self.lead_get(id)?;
        if cur.version != version {
            return Err(stale(&cur, &cur.updated_by));
        }
        Ok(cur)
    }

    pub fn lead_update(
        &mut self,
        id: i64,
        version: i64,
        p: &LeadPatch,
        actor: &str,
    ) -> Result<Lead> {
        let cur = self.fresh_lead(id, version)?;
        if matches!(cur.status, LeadStatus::Converted) {
            return invalid(format!("lead {id} is converted; edit the deal instead"));
        }
        let status = match p.status {
            Some(s @ (LeadStatus::New | LeadStatus::Qualified)) => s,
            Some(_) => return invalid("use disqualify or convert to change the status that way"),
            None => cur.status,
        };
        let title = match &p.title {
            Some(t) => text("lead title", t, 1, 200)?,
            None => cur.title.clone(),
        };
        let person = match &p.person_name {
            Some(v) => opt_text("person name", v.as_deref(), 120)?,
            None => cur.person_name.clone(),
        };
        let org = match &p.org_name {
            Some(v) => opt_text("organization name", v.as_deref(), 120)?,
            None => cur.org_name.clone(),
        };
        let email = match &p.email {
            Some(v) => norm_email(v.as_deref())?,
            None => cur.email.clone(),
        };
        let phone = match &p.phone {
            Some(v) => opt_text("phone", v.as_deref(), 40)?,
            None => cur.phone.clone(),
        };
        let source = match &p.source {
            Some(s) => text("source", s, 0, 80)?,
            None => cur.source.clone(),
        };
        let owner = match &p.owner {
            Some(v) => self.check_owner(v.as_deref())?,
            None => cur.owner.clone(),
        };
        let basis = p.lawful_basis.unwrap_or(cur.lawful_basis);
        let notes = p.notes.clone().unwrap_or_else(|| cur.notes.clone());
        let disq = if status == LeadStatus::Disqualified {
            cur.disqualify_reason.clone()
        } else {
            None
        };
        let tx = self.conn.savepoint()?;
        tx.execute(
            "UPDATE leads SET title = ?1, person_name = ?2, org_name = ?3, email = ?4, phone = ?5, source = ?6, lawful_basis = ?7,
                 owner = ?8, notes = ?9, status = ?10, disqualify_reason = ?11, version = version + 1, updated_by = ?12, updated_at = ?13 WHERE id = ?14",
            params![title, person, org, email, phone, source, basis.as_str(), owner, notes, status.as_str(), disq, actor, now(), id],
        )?;
        record(
            &tx,
            actor,
            "lead.updated",
            "lead",
            Some(id),
            json!({ "title": title, "person_name": person, "email": email, "status": status.as_str(), "owner": owner }),
        )?;
        tx.commit()?;
        self.lead_get(id)
    }

    pub fn lead_disqualify(
        &mut self,
        id: i64,
        version: i64,
        reason: &str,
        actor: &str,
    ) -> Result<Lead> {
        let cur = self.fresh_lead(id, version)?;
        let reason = text("disqualify reason", reason, 3, 200)?;
        if matches!(cur.status, LeadStatus::Converted | LeadStatus::Disqualified) {
            return invalid(format!("lead {id} is already {}", cur.status.as_str()));
        }
        let tx = self.conn.savepoint()?;
        tx.execute(
            "UPDATE leads SET status = 'disqualified', disqualify_reason = ?1, version = version + 1, updated_by = ?2, updated_at = ?3 WHERE id = ?4",
            params![reason, actor, now(), id],
        )?;
        record(
            &tx,
            actor,
            "lead.disqualified",
            "lead",
            Some(id),
            json!({ "reason": reason }),
        )?;
        tx.commit()?;
        self.lead_get(id)
    }

    /// Lead -> organization (reused by e-mail domain or name) + contact
    /// (reused by e-mail) + deal, in one transaction.
    pub fn lead_convert(
        &mut self,
        id: i64,
        version: i64,
        c: &Convert,
        actor: &str,
    ) -> Result<Converted> {
        let cur = self.fresh_lead(id, version)?;
        if matches!(cur.status, LeadStatus::Converted | LeadStatus::Disqualified) {
            return invalid(format!(
                "lead {id} is {} and cannot be converted",
                cur.status.as_str()
            ));
        }
        valid_value(c.value_cents)?;
        valid_currency(c.currency.as_deref())?;
        // Work out reuse before writing anything.
        let domain = org_domain_of(cur.email.as_deref());
        let existing_org = match &domain {
            Some(d) => self.org_by_domain(d)?,
            None => None,
        };
        let existing_org = match (existing_org, &cur.org_name) {
            (Some(o), _) => Some(o),
            (None, Some(n)) => self
                .org_list()?
                .into_iter()
                .find(|o| o.name.eq_ignore_ascii_case(n.trim())),
            (None, None) => None,
        };
        let existing_contact = match &cur.email {
            Some(e) => self.contact_by_email(e)?,
            None => None,
        };
        let reused_org = existing_org.is_some();
        let reused_contact = existing_contact.is_some();

        // Sub-steps use their own transactions; wrap the whole in a savepoint.
        self.conn.execute_batch("SAVEPOINT convert")?;
        let result = (|| -> Result<Converted> {
            let org = match existing_org {
                Some(o) => Some(o),
                None => match &cur.org_name {
                    Some(n) => Some(self.org_add(
                        &NewOrg {
                            name: n.clone(),
                            domain: domain.clone(),
                            owner: cur.owner.clone(),
                            ..Default::default()
                        },
                        actor,
                    )?),
                    None => None,
                },
            };
            let contact = match existing_contact {
                Some(p) => Some(p),
                None => match &cur.person_name {
                    Some(full) => {
                        let (first, last) = split_name(full);
                        Some(self.contact_add(
                            &NewContact {
                                org_id: org.as_ref().map(|o| o.id),
                                first_name: first,
                                last_name: last,
                                email: cur.email.clone(),
                                phone: cur.phone.clone(),
                                owner: cur.owner.clone(),
                                source: cur.source.clone(),
                                lawful_basis: cur.lawful_basis,
                                ..Default::default()
                            },
                            actor,
                        )?)
                    }
                    None => None,
                },
            };
            let deal = self.deal_add(
                &NewDeal {
                    title: c.deal_title.clone().unwrap_or_else(|| cur.title.clone()),
                    pipeline_id: c.pipeline_id,
                    org_id: org.as_ref().map(|o| o.id),
                    contact_id: contact.as_ref().map(|p| p.id),
                    value_cents: c.value_cents,
                    currency: c.currency.clone(),
                    expected_close: c.expected_close,
                    owner: cur.owner.clone(),
                    ..Default::default()
                },
                actor,
            )?;
            self.conn.execute(
                "UPDATE leads SET status = 'converted', converted_deal_id = ?1, version = version + 1, updated_by = ?2, updated_at = ?3 WHERE id = ?4",
                params![deal.id, actor, now(), id],
            )?;
            self.conn.execute(
                "UPDATE activities SET deal_id = ?1, version = version + 1, updated_by = ?2, updated_at = ?3 WHERE lead_id = ?4 AND done = 0",
                params![deal.id, actor, now(), id],
            )?;
            record(
                &self.conn,
                actor,
                "lead.converted",
                "lead",
                Some(id),
                json!({ "deal_id": deal.id, "reused_org": reused_org, "reused_contact": reused_contact }),
            )?;
            Ok(Converted {
                org,
                contact,
                deal,
                reused_org,
                reused_contact,
            })
        })();
        match result {
            Ok(v) => {
                self.conn.execute_batch("RELEASE convert")?;
                Ok(v)
            }
            Err(e) => {
                let _ = self
                    .conn
                    .execute_batch("ROLLBACK TO convert; RELEASE convert");
                Err(e)
            }
        }
    }

    pub fn lead_get(&self, id: i64) -> Result<Lead> {
        self.conn
            .query_row(
                &format!("SELECT {LEAD_COLS} FROM leads WHERE id = ?1"),
                [id],
                lead_row,
            )
            .optional()?
            .ok_or_else(|| CrmError::NotFound(format!("lead {id}")))
    }

    pub fn lead_list(&self, status: Option<LeadStatus>, owner: Option<&str>) -> Result<Vec<Lead>> {
        let mut st = self.conn.prepare(&format!(
            "SELECT {LEAD_COLS} FROM leads WHERE (?1 IS NULL OR status = ?1) AND (?2 IS NULL OR owner = ?2) ORDER BY id"
        ))?;
        let rows = st.query_map(params![status.map(LeadStatus::as_str), owner], lead_row)?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .map_err(CrmError::from)
    }
}
