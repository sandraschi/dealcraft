//! Schema migrations (taskcraft pattern).
//!
//! - A new database gets `SCHEMA_V1`, then every migration, so new and
//!   upgraded databases go through the same code.
//! - Each migration runs in one transaction and stamps `schema_version` in
//!   the same transaction; a failure rolls the step back.
//! - Before the first migration of an existing file, the old file is copied
//!   with `VACUUM INTO '<db>.v<old>.bak'` (never overwriting a backup).
//! - A database newer than this build is refused.

use crate::schema::{SCHEMA_V1, SCHEMA_V2};
use crate::{CrmError, Result, SCHEMA_VERSION};
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde::Serialize;
use std::path::{Path, PathBuf};

pub(crate) struct Migration {
    pub version: i64,
    pub apply: fn(&Transaction<'_>) -> Result<()>,
}

/// Ordered; the last version must equal `SCHEMA_VERSION`.
pub(crate) const MIGRATIONS: &[Migration] = &[Migration {
    version: 2,
    apply: v2,
}];

fn v2(tx: &Transaction<'_>) -> Result<()> {
    tx.execute_batch(SCHEMA_V2)?;
    Ok(())
}

/// What opening the database did to an existing file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Migrated {
    pub from: i64,
    pub to: i64,
    pub backup: Option<PathBuf>,
}

pub(crate) fn version(conn: &Connection) -> Result<i64> {
    let has_meta: Option<String> = conn
        .query_row(
            "SELECT name FROM sqlite_master WHERE type = 'table' AND name = 'meta'",
            [],
            |r| r.get(0),
        )
        .optional()?;
    if has_meta.is_none() {
        return Ok(0);
    }
    let v: Option<String> = conn
        .query_row(
            "SELECT value FROM meta WHERE key = 'schema_version'",
            [],
            |r| r.get(0),
        )
        .optional()?;
    v.map(|s| {
        s.parse::<i64>()
            .map_err(|_| CrmError::Invalid(format!("schema_version {s:?} is not a number")))
    })
    .unwrap_or(Ok(0))
}

fn stamp(tx: &Transaction<'_>, v: i64) -> Result<()> {
    tx.execute(
        "INSERT INTO meta (key, value) VALUES ('schema_version', ?1)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![v.to_string()],
    )?;
    Ok(())
}

fn backup_path(path: &Path, from: i64) -> PathBuf {
    let base = path.with_extension(format!("db.v{from}.bak"));
    let mut p = base.clone();
    let mut n = 1;
    while p.exists() {
        p = PathBuf::from(format!("{}.{n}", base.display()));
        n += 1;
    }
    p
}

pub(crate) fn upgrade(conn: &mut Connection, path: Option<&Path>) -> Result<Option<Migrated>> {
    let found = version(conn)?;
    if found > SCHEMA_VERSION {
        return Err(CrmError::Invalid(format!(
            "database schema v{found} is newer than this dealcraft (v{SCHEMA_VERSION}); update dealcraft"
        )));
    }
    if found == SCHEMA_VERSION {
        return Ok(None);
    }
    if found == 0 {
        let tx = conn.transaction()?;
        tx.execute_batch(SCHEMA_V1)?;
        stamp(&tx, 1)?;
        tx.commit()?;
    }
    let start = version(conn)?;
    let mut backup = None;
    for m in MIGRATIONS.iter().filter(|m| m.version > start) {
        if backup.is_none() && found > 0 {
            if let Some(p) = path {
                let b = backup_path(p, found);
                conn.execute("VACUUM INTO ?1", params![b.display().to_string()])?;
                backup = Some(b);
            }
        }
        let tx = conn.transaction()?;
        (m.apply)(&tx)?;
        stamp(&tx, m.version)?;
        tx.commit()?;
    }
    Ok((found > 0).then_some(Migrated {
        from: found,
        to: SCHEMA_VERSION,
        backup,
    }))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn migration_v1_to_v2_keeps_data() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("deals.db");
        {
            let mut conn = Connection::open(&db).unwrap();
            let tx = conn.transaction().unwrap();
            tx.execute_batch(SCHEMA_V1).unwrap();
            stamp(&tx, 1).unwrap();
            tx.execute(
                "INSERT INTO pipelines (name, position) VALUES ('Old', 0)",
                [],
            )
            .unwrap();
            tx.commit().unwrap();
        }
        let (crm, migrated) = crate::Crm::open_reporting(&db).unwrap();
        let m = migrated.unwrap();
        assert_eq!((m.from, m.to), (1, 2));
        assert!(m.backup.unwrap().exists());
        assert_eq!(crm.schema_version().unwrap(), 2);
        let names: Vec<String> = crm
            .pipeline_list()
            .unwrap()
            .into_iter()
            .map(|p| p.name)
            .collect();
        assert!(names.contains(&"Old".to_string()));
    }
}
