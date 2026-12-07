//! GDPR (DSGVO) Art. 15 export and Art. 17 erase for contact people and leads.
//!
//! Erase removes the person and everything that only concerns them, keeps
//! business records (deals, shared activities) with the link cleared, and
//! scrubs every history payload that names the person or their e-mail.

use crate::{record, Crm, Event, Result};
use rusqlite::params;
use serde_json::{json, Value};

/// History rows about a person: their own entity rows, or payloads that
/// contain any of the given strings (case-insensitive).
fn matching_events(c: &Crm, entity: &str, id: i64, needles: &[String]) -> Result<Vec<Event>> {
    let all = c.events_since(0, 10_000_000)?;
    Ok(all
        .into_iter()
        .filter(|e| {
            (e.entity == entity && e.entity_id == Some(id)) || {
                let p = e.payload.to_string().to_lowercase();
                needles
                    .iter()
                    .any(|n| !n.is_empty() && p.contains(&n.to_lowercase()))
            }
        })
        .collect())
}

fn scrub(conn: &rusqlite::Connection, events: &[Event]) -> Result<usize> {
    for e in events {
        conn.execute(
            "UPDATE events SET payload = '{\"erased\":true}' WHERE id = ?1",
            [e.id],
        )?;
    }
    Ok(events.len())
}

impl Crm {
    pub fn gdpr_export_contact(&self, id: i64) -> Result<Value> {
        let p = self.contact_get(id)?;
        let org = match p.org_id {
            Some(o) => Some(self.org_get(o)?),
            None => None,
        };
        let deals = self.deal_list(&crate::DealFilter {
            contact_id: Some(id),
            ..Default::default()
        })?;
        let acts = self.activity_list(
            &crate::ActivityFilter {
                contact_id: Some(id),
                include_done: true,
                ..Default::default()
            },
            chrono::Local::now().date_naive(),
        )?;
        let mut needles = vec![p.full_name()];
        needles.extend(p.email.clone());
        let history = matching_events(self, "contact", id, &needles)?;
        Ok(json!({
            "exported_at": crate::now(),
            "contact": p,
            "organization": org,
            "deals": deals,
            "activities": acts,
            "mail": self.mail_list(Some(id), None)?,
            "history": history,
        }))
    }

    pub fn gdpr_export_lead(&self, id: i64) -> Result<Value> {
        let l = self.lead_get(id)?;
        let acts = self.activity_list(
            &crate::ActivityFilter {
                lead_id: Some(id),
                include_done: true,
                ..Default::default()
            },
            chrono::Local::now().date_naive(),
        )?;
        let mut needles: Vec<String> = l.person_name.clone().into_iter().collect();
        needles.extend(l.email.clone());
        let history = matching_events(self, "lead", id, &needles)?;
        Ok(json!({
            "exported_at": crate::now(),
            "lead": l,
            "activities": acts,
            "history": history,
        }))
    }

    pub fn gdpr_erase_contact(&mut self, id: i64, actor: &str) -> Result<Value> {
        let p = self.contact_get(id)?;
        let mut needles = vec![p.full_name()];
        needles.extend(p.email.clone());
        let events = matching_events(self, "contact", id, &needles)?;
        let sp = self.conn.savepoint()?;
        // Mail rows carry addresses: drop every row of this contact or
        // naming its address (before activities, which they point at).
        let mail_deleted = sp.execute(
            "DELETE FROM mail_log WHERE contact_id = ?1
             OR (?2 IS NOT NULL AND (from_addr = ?2 OR instr(to_addrs, ?2) > 0))",
            params![id, p.email],
        )?;
        let activities_deleted = sp.execute(
            "DELETE FROM activities WHERE contact_id = ?1 AND deal_id IS NULL AND org_id IS NULL AND lead_id IS NULL",
            [id],
        )?;
        sp.execute(
            "UPDATE activities SET contact_id = NULL WHERE contact_id = ?1",
            [id],
        )?;
        let deals_unlinked = sp.execute(
            "UPDATE deals SET contact_id = NULL WHERE contact_id = ?1",
            [id],
        )?;
        let leads_scrubbed = match &p.email {
            Some(e) => sp.execute(
                "UPDATE leads SET person_name = NULL, email = NULL, phone = NULL WHERE email = ?1",
                params![e],
            )?,
            None => 0,
        };
        sp.execute("DELETE FROM contacts WHERE id = ?1", [id])?;
        let history_scrubbed = scrub(&sp, &events)?;
        record(&sp, actor, "contact.erased", "contact", Some(id), json!({}))?;
        sp.commit()?;
        Ok(json!({
            "activities_deleted": activities_deleted,
            "deals_unlinked": deals_unlinked,
            "leads_scrubbed": leads_scrubbed,
            "mail_deleted": mail_deleted,
            "history_scrubbed": history_scrubbed,
        }))
    }

    pub fn gdpr_erase_lead(&mut self, id: i64, actor: &str) -> Result<Value> {
        let l = self.lead_get(id)?;
        let mut needles: Vec<String> = l.person_name.clone().into_iter().collect();
        needles.extend(l.email.clone());
        let events = matching_events(self, "lead", id, &needles)?;
        let sp = self.conn.savepoint()?;
        let activities_deleted = sp.execute(
            "DELETE FROM activities WHERE lead_id = ?1 AND deal_id IS NULL AND org_id IS NULL AND contact_id IS NULL",
            [id],
        )?;
        sp.execute(
            "UPDATE activities SET lead_id = NULL WHERE lead_id = ?1",
            [id],
        )?;
        sp.execute("DELETE FROM leads WHERE id = ?1", [id])?;
        let history_scrubbed = scrub(&sp, &events)?;
        record(&sp, actor, "lead.erased", "lead", Some(id), json!({}))?;
        sp.commit()?;
        Ok(
            json!({ "activities_deleted": activities_deleted, "history_scrubbed": history_scrubbed }),
        )
    }
}
