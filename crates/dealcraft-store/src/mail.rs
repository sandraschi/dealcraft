//! Mail log (messages matched to contacts by address) and bus
//! de-duplication. Parsing .eml files is the core's job; the store only
//! sees the header fields it needs.

use crate::people::norm_email;
use crate::{invalid, now, record, Crm, CrmError, Result};
use rusqlite::{params, OptionalExtension};
use serde::Serialize;
use serde_json::json;

/// Header fields of one message.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MailIn {
    pub message_id: String,
    /// RFC 3339 or `YYYY-MM-DD...`; the first 10 characters date the activity.
    pub at: String,
    pub from: String,
    pub to: Vec<String>,
    pub subject: String,
    /// Where the .eml came from (shown, never opened again).
    pub path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "result", rename_all = "lowercase")]
pub enum MailLogged {
    Logged {
        activity_id: i64,
        contact_id: i64,
        deal_id: Option<i64>,
    },
    Duplicate,
    Unmatched,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MailRow {
    pub id: i64,
    pub message_id: String,
    pub direction: String,
    pub at: String,
    pub from: String,
    pub to: Vec<String>,
    pub subject: String,
    pub contact_id: Option<i64>,
    pub deal_id: Option<i64>,
    pub activity_id: Option<i64>,
    pub path: Option<String>,
}

fn cut(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

impl Crm {
    /// The open deal a message about this contact belongs to: the contact's
    /// most recently changed open deal, else its organization's.
    fn open_deal_for(&self, contact_id: i64, org_id: Option<i64>) -> Result<Option<i64>> {
        let q = "SELECT id FROM deals WHERE status = 'open' AND {col} = ?1 ORDER BY updated_at DESC, id DESC LIMIT 1";
        let by_contact: Option<i64> = self
            .conn
            .query_row(&q.replace("{col}", "contact_id"), [contact_id], |r| {
                r.get(0)
            })
            .optional()?;
        if by_contact.is_some() {
            return Ok(by_contact);
        }
        match org_id {
            Some(o) => Ok(self
                .conn
                .query_row(&q.replace("{col}", "org_id"), [o], |r| r.get(0))
                .optional()?),
            None => Ok(None),
        }
    }

    /// Log one message: a done `email` activity on the first contact whose
    /// address appears (sender first), plus a mail_log row.
    pub fn mail_log(&mut self, m: &MailIn, actor: &str) -> Result<MailLogged> {
        let mid = m.message_id.trim();
        if mid.is_empty() {
            return invalid("message id is empty");
        }
        let seen: Option<i64> = self
            .conn
            .query_row(
                "SELECT id FROM mail_log WHERE message_id = ?1",
                [mid],
                |r| r.get(0),
            )
            .optional()?;
        if seen.is_some() {
            return Ok(MailLogged::Duplicate);
        }
        let from = norm_email(Some(&m.from)).ok().flatten();
        let to: Vec<String> =
            m.to.iter()
                .filter_map(|t| norm_email(Some(t)).ok().flatten())
                .collect();
        let mut hit = None;
        for (i, addr) in from.iter().chain(to.iter()).enumerate() {
            if let Some(c) = self.contact_by_email(addr)? {
                hit = Some((c, i == 0 && from.is_some()));
                break;
            }
        }
        let Some((contact, inbound)) = hit else {
            return Ok(MailLogged::Unmatched);
        };
        let deal_id = self.open_deal_for(contact.id, contact.org_id)?;
        let subject = if m.subject.trim().is_empty() {
            "(no subject)".to_string()
        } else {
            m.subject.trim().to_string()
        };
        let day =
            m.at.get(..10)
                .filter(|d| chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").is_ok())
                .map(str::to_string);
        let direction = if inbound { "in" } else { "out" };
        let t = now();
        let tx = self.conn.savepoint()?;
        tx.execute(
            "INSERT INTO activities (kind, subject, due_date, done, done_on, owner, deal_id, contact_id, org_id, notes, updated_by, created_at, updated_at)
             VALUES ('email', ?1, ?2, 1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9)",
            params![
                cut(&subject, 200),
                day,
                contact.owner,
                deal_id,
                contact.id,
                contact.org_id,
                format!("{} e-mail", if inbound { "Incoming" } else { "Outgoing" }),
                actor,
                t
            ],
        )?;
        let activity_id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO mail_log (message_id, direction, at, from_addr, to_addrs, subject, contact_id, deal_id, activity_id, path, logged_at, logged_by)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                mid,
                direction,
                m.at,
                from.clone().unwrap_or_else(|| cut(&m.from, 254)),
                to.join(", "),
                cut(&subject, 1000),
                contact.id,
                deal_id,
                activity_id,
                m.path,
                t,
                actor
            ],
        )?;
        record(
            &tx,
            actor,
            "mail.logged",
            "activity",
            Some(activity_id),
            json!({ "direction": direction, "contact_id": contact.id, "deal_id": deal_id }),
        )?;
        tx.commit()?;
        Ok(MailLogged::Logged {
            activity_id,
            contact_id: contact.id,
            deal_id,
        })
    }

    /// Logged messages, newest first, optionally for one contact or deal.
    pub fn mail_list(&self, contact_id: Option<i64>, deal_id: Option<i64>) -> Result<Vec<MailRow>> {
        let mut st = self.conn.prepare(
            "SELECT id, message_id, direction, at, from_addr, to_addrs, subject, contact_id, deal_id, activity_id, path
             FROM mail_log WHERE (?1 IS NULL OR contact_id = ?1) AND (?2 IS NULL OR deal_id = ?2)
             ORDER BY at DESC, id DESC",
        )?;
        let rows = st.query_map(params![contact_id, deal_id], |r| {
            let to: String = r.get(5)?;
            Ok(MailRow {
                id: r.get(0)?,
                message_id: r.get(1)?,
                direction: r.get(2)?,
                at: r.get(3)?,
                from: r.get(4)?,
                to: to
                    .split(", ")
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .collect(),
                subject: r.get(6)?,
                contact_id: r.get(7)?,
                deal_id: r.get(8)?,
                activity_id: r.get(9)?,
                path: r.get(10)?,
            })
        })?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .map_err(CrmError::from)
    }

    /// Whether a bus event id was already applied.
    pub fn bus_seen(&self, event_id: &str) -> Result<bool> {
        Ok(self
            .conn
            .query_row(
                "SELECT 1 FROM bus_seen WHERE event_id = ?1",
                [event_id],
                |_| Ok(()),
            )
            .optional()?
            .is_some())
    }

    /// Apply `f` at most once per bus event: the writes in `f` and the seen
    /// mark commit together or not at all. `None` = already applied.
    pub fn once_per_event<T>(
        &mut self,
        event_id: &str,
        kind: &str,
        f: impl FnOnce(&mut Crm) -> Result<T>,
    ) -> Result<Option<T>> {
        if self.bus_seen(event_id)? {
            return Ok(None);
        }
        self.conn.execute_batch("SAVEPOINT bus_event")?;
        let out = f(self).and_then(|v| {
            self.conn.execute(
                "INSERT INTO bus_seen (event_id, kind, at) VALUES (?1, ?2, ?3)",
                params![event_id, kind, now()],
            )?;
            Ok(v)
        });
        match out {
            Ok(v) => {
                self.conn.execute_batch("RELEASE bus_event")?;
                Ok(Some(v))
            }
            Err(e) => {
                self.conn
                    .execute_batch("ROLLBACK TO bus_event; RELEASE bus_event")?;
                Err(e)
            }
        }
    }
}
