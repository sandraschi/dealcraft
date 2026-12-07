//! dealcraft-store: the sales CRM data for a small team.
//!
//! Invariants:
//! - Every write appends one row to `events` in the same transaction (the
//!   team host's change feed and the audit trail).
//! - Every editable row has `version` and `updated_by`; a write with a stale
//!   version fails with [`CrmError::Conflict`] carrying the current row.
//! - Contact data is business data only; GDPR export and erase are built in.
//! - Money is integer cents; totals count EUR only and never convert.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod activities;
mod gdpr;
mod leads;
mod mail;
mod migrate;
mod people;
mod quotes;

pub use mail::{MailIn, MailLogged, MailRow};

pub use quotes::{
    quote_totals, NewQuoteLine, Quote, QuoteLine, QuoteStatus, QuoteTotals, VAT_RATES,
};

pub use activities::{Activity, ActivityFilter, ActivityKind, ActivityPatch, Due, NewActivity};
pub use leads::{Convert, Converted, Lead, LeadPatch, LeadStatus, NewLead, FREE_MAIL_DOMAINS};
mod pipeline;
mod schema;

pub use pipeline::{
    weighted, Board, Column, Deal, DealFilter, DealPatch, DealStatus, NewDeal, Pipeline, Stage,
    StageChange,
};

pub use people::{Contact, ContactPatch, LawfulBasis, NewContact, NewOrg, Org, OrgPatch, Owner};

use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::Value;
use std::path::Path;

pub use migrate::Migrated;

pub const SCHEMA_VERSION: i64 = 2;

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum CrmError {
    #[error("database: {0}")]
    Db(String),
    #[error("invalid: {0}")]
    Invalid(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("changed by {changed_by} since you read it")]
    Conflict { current: Value, changed_by: String },
}

impl From<rusqlite::Error> for CrmError {
    fn from(e: rusqlite::Error) -> Self {
        CrmError::Db(e.to_string())
    }
}

pub type Result<T> = std::result::Result<T, CrmError>;

pub(crate) fn now() -> String {
    Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

pub(crate) fn invalid<T>(msg: impl Into<String>) -> Result<T> {
    Err(CrmError::Invalid(msg.into()))
}

/// Conflict error for a stale write.
pub(crate) fn stale<T: Serialize>(current: &T, changed_by: &str) -> CrmError {
    CrmError::Conflict {
        current: serde_json::to_value(current).unwrap_or(Value::Null),
        changed_by: changed_by.to_string(),
    }
}

/// One row of the history / change feed.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Event {
    pub id: i64,
    pub at: String,
    pub actor: String,
    pub kind: String,
    pub entity: String,
    pub entity_id: Option<i64>,
    pub payload: Value,
}

/// Append a history row. Call inside the write's transaction.
pub(crate) fn record(
    conn: &Connection,
    actor: &str,
    kind: &str,
    entity: &str,
    entity_id: Option<i64>,
    payload: Value,
) -> Result<()> {
    conn.execute(
        "INSERT INTO events (at, actor, kind, entity, entity_id, payload) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![now(), actor, kind, entity, entity_id, payload.to_string()],
    )?;
    Ok(())
}

pub struct Crm {
    pub(crate) conn: Connection,
}

impl Crm {
    /// Open or create a database file, upgrading older schemas (with a
    /// backup of the old file) and refusing newer ones.
    pub fn open(path: &Path) -> Result<Crm> {
        Self::open_reporting(path).map(|(crm, _)| crm)
    }

    /// Like [`Crm::open`], also saying whether an existing file was upgraded.
    pub fn open_reporting(path: &Path) -> Result<(Crm, Option<Migrated>)> {
        if let Some(dir) = path.parent() {
            if !dir.as_os_str().is_empty() {
                std::fs::create_dir_all(dir).map_err(|e| CrmError::Db(e.to_string()))?;
            }
        }
        let mut conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        let migrated = Self::prepare(&mut conn, Some(path))?;
        let mut crm = Crm { conn };
        crm.seed_defaults()?;
        Ok((crm, migrated))
    }

    pub fn open_memory() -> Result<Crm> {
        let mut conn = Connection::open_in_memory()?;
        Self::prepare(&mut conn, None)?;
        let mut crm = Crm { conn };
        crm.seed_defaults()?;
        Ok(crm)
    }

    fn prepare(conn: &mut Connection, path: Option<&Path>) -> Result<Option<Migrated>> {
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        migrate::upgrade(conn, path)
    }

    /// Defaults a new database needs (the "Sales" pipeline). Idempotent.
    fn seed_defaults(&mut self) -> Result<()> {
        self.seed_default_pipeline()
    }

    pub fn schema_version(&self) -> Result<i64> {
        migrate::version(&self.conn)
    }

    /// Consistent copy of the database to a new file (never overwrites).
    pub fn backup_to(&self, dest: &Path) -> Result<()> {
        if dest.exists() {
            return invalid(format!(
                "{} already exists; backups never overwrite",
                dest.display()
            ));
        }
        self.conn
            .backup(
                rusqlite::MAIN_DB,
                dest,
                None::<fn(rusqlite::backup::Progress)>,
            )
            .map_err(CrmError::from)
    }

    /// History rows newer than `since`, oldest first.
    pub fn events_since(&self, since: i64, limit: usize) -> Result<Vec<Event>> {
        let limit = i64::try_from(limit.min(10_000)).unwrap_or(500);
        let mut st = self.conn.prepare(
            "SELECT id, at, actor, kind, entity, entity_id, payload FROM events WHERE id > ?1 ORDER BY id LIMIT ?2",
        )?;
        let rows = st.query_map(params![since, limit], |r| {
            let payload: String = r.get(6)?;
            Ok(Event {
                id: r.get(0)?,
                at: r.get(1)?,
                actor: r.get(2)?,
                kind: r.get(3)?,
                entity: r.get(4)?,
                entity_id: r.get(5)?,
                payload: serde_json::from_str(&payload).unwrap_or(Value::Null),
            })
        })?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .map_err(CrmError::from)
    }

    /// A setting (`company.name` etc.); None when unset.
    pub fn setting_get(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row(
                "SELECT value FROM meta WHERE key = ?1",
                [format!("setting.{key}")],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// Set (or with None clear) a setting. Keys: a-z, 0-9, '.', '_'.
    pub fn setting_set(&mut self, key: &str, value: Option<&str>, actor: &str) -> Result<()> {
        if key.is_empty()
            || key.len() > 64
            || !key
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.' || c == '_')
        {
            return invalid(format!("setting key {key:?}"));
        }
        let value = value.map(str::trim).filter(|v| !v.is_empty());
        if value.is_some_and(|v| v.chars().count() > 2000) {
            return invalid("setting value: at most 2000 characters");
        }
        let k = format!("setting.{key}");
        let tx = self.conn.savepoint()?;
        match value {
            Some(v) => tx.execute(
                "INSERT INTO meta (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![k, v],
            )?,
            None => tx.execute("DELETE FROM meta WHERE key = ?1", [&k])?,
        };
        record(
            &tx,
            actor,
            "setting.changed",
            "setting",
            None,
            serde_json::json!({ "key": key }),
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Highest event id (0 when empty).
    pub fn last_event_id(&self) -> Result<i64> {
        Ok(self
            .conn
            .query_row("SELECT MAX(id) FROM events", [], |r| {
                r.get::<_, Option<i64>>(0)
            })
            .optional()?
            .flatten()
            .unwrap_or(0))
    }
}
