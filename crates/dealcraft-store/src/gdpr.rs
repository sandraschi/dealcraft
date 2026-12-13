//! GDPR (DSGVO) Art. 15 export and Art. 17 erase for contact people and leads.
//!
//! Erase removes the person and everything that only concerns them, keeps
//! business records (deals, shared activities) with the link cleared, and
//! scrubs every history payload that names the person or their e-mail.

use crate::{record, Crm, Event, Result};
use rusqlite::params;
use serde_json::{json, Value};

/// Whether `needle` occurs in `haystack` as a whole name or address: the
/// characters around it are not part of a word or an e-mail address. Both
/// are expected in lower case. `ann@firma.example` does not match inside
/// `joann@firma.example`, and `ann` does not match inside `joanna`. A full
/// stop right after the needle counts as the end of a sentence.
fn mentions(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return false;
    }
    let in_word = |c: char| c.is_alphanumeric() || "._%+-@".contains(c);
    let mut start = 0;
    while let Some(pos) = haystack[start..].find(needle) {
        let at = start + pos;
        let end = at + needle.len();
        let before_ok = haystack[..at]
            .chars()
            .next_back()
            .is_none_or(|c| !in_word(c));
        let mut rest = haystack[end..].chars();
        let after_ok = match rest.next() {
            None => true,
            Some('.') => !rest.next().is_some_and(char::is_alphanumeric),
            Some(c) => !in_word(c),
        };
        if before_ok && after_ok {
            return true;
        }
        start = at + needle.chars().next().map_or(1, char::len_utf8);
    }
    false
}

/// Whether one stored address is exactly `target` (already lower case).
fn same_address(stored: &str, target: &str) -> bool {
    stored.trim().to_lowercase() == target
}

/// History rows about a person: their own entity rows, or payloads that
/// name one of the given strings as a whole name or address
/// (case-insensitive, see [`mentions`]).
fn matching_events(c: &Crm, entity: &str, id: i64, needles: &[String]) -> Result<Vec<Event>> {
    let needles: Vec<String> = needles
        .iter()
        .map(|n| n.trim().to_lowercase())
        .filter(|n| !n.is_empty())
        .collect();
    let all = c.events_since(0, 10_000_000)?;
    Ok(all
        .into_iter()
        .filter(|e| {
            (e.entity == entity && e.entity_id == Some(id)) || {
                let p = e.payload.to_string().to_lowercase();
                needles.iter().any(|n| mentions(&p, n))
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
        let target = p
            .email
            .as_deref()
            .map(|e| e.trim().to_lowercase())
            .filter(|e| !e.is_empty());
        let sp = self.conn.savepoint()?;
        // Mail rows carry addresses: drop every row of this contact or with
        // its exact address as sender or one of the recipients (before
        // activities, which they point at). A substring match here would
        // also delete mail of joann@ when ann@ is erased.
        let mut doomed: Vec<i64> = Vec::new();
        {
            let mut st = sp.prepare("SELECT id, contact_id, from_addr, to_addrs FROM mail_log")?;
            let rows = st.query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, Option<i64>>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                ))
            })?;
            for row in rows {
                let (mail_id, contact_id, from, to) = row?;
                let named = target.as_deref().is_some_and(|t| {
                    same_address(&from, t) || to.split(',').any(|a| same_address(a, t))
                });
                if contact_id == Some(id) || named {
                    doomed.push(mail_id);
                }
            }
        }
        let mut mail_deleted = 0usize;
        for mail_id in &doomed {
            mail_deleted += sp.execute("DELETE FROM mail_log WHERE id = ?1", [mail_id])?;
        }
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
        let leads_scrubbed = match &target {
            Some(e) => sp.execute(
                "UPDATE leads SET person_name = NULL, email = NULL, phone = NULL WHERE lower(trim(email)) = ?1",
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

#[cfg(test)]
mod tests {
    use super::{mentions, same_address};

    #[test]
    fn mentions_whole_names_and_addresses_only() {
        assert!(mentions(
            r#"{"to":"ann@firma.example"}"#,
            "ann@firma.example"
        ));
        assert!(!mentions(
            r#"{"to":"joann@firma.example"}"#,
            "ann@firma.example"
        ));
        assert!(!mentions("ann@firma.example.org", "ann@firma.example"));
        assert!(mentions("write to ann@firma.example.", "ann@firma.example"));
        assert!(mentions("ann mocky called", "ann mocky"));
        assert!(!mentions("joanna mocky called", "anna mocky"));
        assert!(!mentions("hannes", "ann"));
        assert!(mentions("joann, ann", "ann"));
        assert!(!mentions("anything", ""));
        assert!(mentions("grüße an müller", "müller"));
    }

    #[test]
    fn same_address_is_exact_and_case_insensitive() {
        assert!(same_address(" Ann@Firma.example ", "ann@firma.example"));
        assert!(!same_address("joann@firma.example", "ann@firma.example"));
    }
}
