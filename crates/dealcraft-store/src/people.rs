//! Owners (salespeople), organizations and contact people.

use crate::{invalid, now, record, stale, Crm, CrmError, Result};
use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::str::FromStr;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Owner {
    pub handle: String,
    pub display: String,
    pub active: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LawfulBasis {
    #[default]
    LegitimateInterest,
    Consent,
    Contract,
}

impl LawfulBasis {
    pub fn as_str(self) -> &'static str {
        match self {
            LawfulBasis::LegitimateInterest => "legitimate_interest",
            LawfulBasis::Consent => "consent",
            LawfulBasis::Contract => "contract",
        }
    }
}

impl FromStr for LawfulBasis {
    type Err = CrmError;
    fn from_str(s: &str) -> Result<Self> {
        match s {
            "legitimate_interest" => Ok(LawfulBasis::LegitimateInterest),
            "consent" => Ok(LawfulBasis::Consent),
            "contract" => Ok(LawfulBasis::Contract),
            other => invalid(format!(
                "lawful basis {other:?}: use legitimate_interest, consent or contract"
            )),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Org {
    pub id: i64,
    pub name: String,
    pub domain: Option<String>,
    pub phone: Option<String>,
    pub owner: Option<String>,
    pub notes: String,
    pub version: i64,
    pub updated_by: String,
}

#[derive(Debug, Clone, Default)]
pub struct NewOrg {
    pub name: String,
    pub domain: Option<String>,
    pub phone: Option<String>,
    pub owner: Option<String>,
    pub notes: String,
}

/// Outer Option = unchanged, inner None = clear.
#[derive(Debug, Clone, Default)]
pub struct OrgPatch {
    pub name: Option<String>,
    pub domain: Option<Option<String>>,
    pub phone: Option<Option<String>>,
    pub owner: Option<Option<String>>,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Contact {
    pub id: i64,
    pub org_id: Option<i64>,
    pub first_name: String,
    pub last_name: String,
    pub role: Option<String>,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub owner: Option<String>,
    pub source: String,
    pub lawful_basis: LawfulBasis,
    pub notes: String,
    pub version: i64,
    pub updated_by: String,
}

impl Contact {
    pub fn full_name(&self) -> String {
        format!("{} {}", self.first_name, self.last_name)
            .trim()
            .to_string()
    }
}

#[derive(Debug, Clone, Default)]
pub struct NewContact {
    pub org_id: Option<i64>,
    pub first_name: String,
    pub last_name: String,
    pub role: Option<String>,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub owner: Option<String>,
    pub source: String,
    pub lawful_basis: LawfulBasis,
    pub notes: String,
}

#[derive(Debug, Clone, Default)]
pub struct ContactPatch {
    pub org_id: Option<Option<i64>>,
    pub first_name: Option<String>,
    pub last_name: Option<String>,
    pub role: Option<Option<String>>,
    pub email: Option<Option<String>>,
    pub phone: Option<Option<String>>,
    pub owner: Option<Option<String>>,
    pub source: Option<String>,
    pub lawful_basis: Option<LawfulBasis>,
    pub notes: Option<String>,
}

// ---------- validation helpers (shared with leads) ----------

pub(crate) fn valid_handle(h: &str) -> Result<()> {
    let ok = (1..=32).contains(&h.len())
        && !h.starts_with('.')
        && h.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._-".contains(&b));
    if ok {
        Ok(())
    } else {
        invalid(format!(
            "owner handle {h:?}: 1-32 characters from a-z, 0-9, '.', '_', '-'"
        ))
    }
}

pub(crate) fn text(field: &str, s: &str, min: usize, max: usize) -> Result<String> {
    let t = s.trim().to_string();
    let n = t.chars().count();
    if n < min || n > max {
        return invalid(format!("{field} must be {min}-{max} characters"));
    }
    Ok(t)
}

pub(crate) fn opt_text(field: &str, s: Option<&str>, max: usize) -> Result<Option<String>> {
    match s.map(str::trim) {
        None | Some("") => Ok(None),
        Some(t) => text(field, t, 1, max).map(Some),
    }
}

pub(crate) fn norm_email(s: Option<&str>) -> Result<Option<String>> {
    let Some(raw) = s.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let e = raw.to_lowercase();
    let mut parts = e.split('@');
    let (Some(local), Some(dom), None) = (parts.next(), parts.next(), parts.next()) else {
        return invalid(format!("e-mail {raw:?} is not valid"));
    };
    let dom_ok = dom
        .rsplit_once('.')
        .is_some_and(|(a, b)| !a.is_empty() && b.len() >= 2);
    if local.is_empty() || !dom_ok || e.chars().any(char::is_whitespace) || e.len() > 254 {
        return invalid(format!("e-mail {raw:?} is not valid"));
    }
    Ok(Some(e))
}

pub(crate) fn email_domain(email: &str) -> Option<&str> {
    email.split_once('@').map(|(_, d)| d)
}

fn norm_domain(s: Option<&str>) -> Result<Option<String>> {
    let Some(raw) = s.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let d = raw.to_lowercase();
    let ok = d.contains('.')
        && !d.contains("://")
        && !d.contains('/')
        && !d.contains('@')
        && !d.chars().any(char::is_whitespace)
        && d.len() <= 253;
    if ok {
        Ok(Some(d))
    } else {
        invalid(format!(
            "domain {raw:?}: give the bare domain, e.g. mock.example"
        ))
    }
}

fn dup(e: rusqlite::Error, what: String) -> CrmError {
    match e {
        rusqlite::Error::SqliteFailure(f, _)
            if f.code == rusqlite::ErrorCode::ConstraintViolation =>
        {
            CrmError::Invalid(format!("{what} already exists"))
        }
        other => CrmError::from(other),
    }
}

const ORG_COLS: &str = "id, name, domain, phone, owner, notes, version, updated_by";
const CONTACT_COLS: &str = "id, org_id, first_name, last_name, role, email, phone, owner, source, lawful_basis, notes, version, updated_by";

fn org_row(r: &Row<'_>) -> rusqlite::Result<Org> {
    Ok(Org {
        id: r.get(0)?,
        name: r.get(1)?,
        domain: r.get(2)?,
        phone: r.get(3)?,
        owner: r.get(4)?,
        notes: r.get(5)?,
        version: r.get(6)?,
        updated_by: r.get(7)?,
    })
}

fn contact_row(r: &Row<'_>) -> rusqlite::Result<Contact> {
    let basis: String = r.get(9)?;
    Ok(Contact {
        id: r.get(0)?,
        org_id: r.get(1)?,
        first_name: r.get(2)?,
        last_name: r.get(3)?,
        role: r.get(4)?,
        email: r.get(5)?,
        phone: r.get(6)?,
        owner: r.get(7)?,
        source: r.get(8)?,
        lawful_basis: basis.parse().unwrap_or_default(),
        notes: r.get(10)?,
        version: r.get(11)?,
        updated_by: r.get(12)?,
    })
}

impl Crm {
    // ---------- owners ----------

    pub fn owner_upsert(&mut self, handle: &str, display: &str, actor: &str) -> Result<Owner> {
        valid_handle(handle)?;
        let display = text(
            "display name",
            if display.trim().is_empty() {
                handle
            } else {
                display
            },
            1,
            120,
        )?;
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO owners (handle, display) VALUES (?1, ?2)
             ON CONFLICT(handle) DO UPDATE SET display = excluded.display",
            params![handle, display],
        )?;
        record(
            &tx,
            actor,
            "owner.upserted",
            "owner",
            None,
            json!({ "handle": handle, "display": display }),
        )?;
        tx.commit()?;
        self.owner_get(handle)
    }

    pub fn owner_set_active(&mut self, handle: &str, active: bool, actor: &str) -> Result<Owner> {
        self.owner_get(handle)?;
        let tx = self.conn.transaction()?;
        tx.execute(
            "UPDATE owners SET active = ?1 WHERE handle = ?2",
            params![active, handle],
        )?;
        record(
            &tx,
            actor,
            "owner.active",
            "owner",
            None,
            json!({ "handle": handle, "active": active }),
        )?;
        tx.commit()?;
        self.owner_get(handle)
    }

    pub fn owner_get(&self, handle: &str) -> Result<Owner> {
        self.conn
            .query_row(
                "SELECT handle, display, active FROM owners WHERE handle = ?1",
                [handle],
                |r| {
                    Ok(Owner {
                        handle: r.get(0)?,
                        display: r.get(1)?,
                        active: r.get(2)?,
                    })
                },
            )
            .optional()?
            .ok_or_else(|| CrmError::NotFound(format!("owner {handle:?}")))
    }

    pub fn owner_list(&self) -> Result<Vec<Owner>> {
        let mut st = self
            .conn
            .prepare("SELECT handle, display, active FROM owners ORDER BY handle")?;
        let rows = st.query_map([], |r| {
            Ok(Owner {
                handle: r.get(0)?,
                display: r.get(1)?,
                active: r.get(2)?,
            })
        })?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .map_err(CrmError::from)
    }

    /// None stays None; a handle must be an active owner.
    pub(crate) fn check_owner(&self, owner: Option<&str>) -> Result<Option<String>> {
        let Some(h) = owner.map(str::trim).filter(|s| !s.is_empty()) else {
            return Ok(None);
        };
        match self.owner_get(h) {
            Ok(o) if o.active => Ok(Some(o.handle)),
            Ok(_) => invalid(format!("owner {h:?} is not active")),
            Err(CrmError::NotFound(_)) => invalid(format!("owner {h:?} does not exist")),
            Err(e) => Err(e),
        }
    }

    // ---------- organizations ----------

    pub fn org_add(&mut self, o: &NewOrg, actor: &str) -> Result<Org> {
        let name = text("organization name", &o.name, 1, 120)?;
        let domain = norm_domain(o.domain.as_deref())?;
        let phone = opt_text("phone", o.phone.as_deref(), 40)?;
        let owner = self.check_owner(o.owner.as_deref())?;
        let t = now();
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO organizations (name, domain, phone, owner, notes, updated_by, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
            params![name, domain, phone, owner, o.notes, actor, t],
        )
        .map_err(|e| dup(e, format!("organization with domain {}", domain.clone().unwrap_or_default())))?;
        let id = tx.last_insert_rowid();
        record(
            &tx,
            actor,
            "org.added",
            "org",
            Some(id),
            json!({ "name": name, "domain": domain }),
        )?;
        tx.commit()?;
        self.org_get(id)
    }

    pub fn org_update(&mut self, id: i64, version: i64, p: &OrgPatch, actor: &str) -> Result<Org> {
        let cur = self.org_get(id)?;
        if cur.version != version {
            return Err(stale(&cur, &cur.updated_by));
        }
        let name = match &p.name {
            Some(n) => text("organization name", n, 1, 120)?,
            None => cur.name.clone(),
        };
        let domain = match &p.domain {
            Some(d) => norm_domain(d.as_deref())?,
            None => cur.domain.clone(),
        };
        let phone = match &p.phone {
            Some(v) => opt_text("phone", v.as_deref(), 40)?,
            None => cur.phone.clone(),
        };
        let owner = match &p.owner {
            Some(v) => self.check_owner(v.as_deref())?,
            None => cur.owner.clone(),
        };
        let notes = p.notes.clone().unwrap_or_else(|| cur.notes.clone());
        let tx = self.conn.transaction()?;
        tx.execute(
            "UPDATE organizations SET name = ?1, domain = ?2, phone = ?3, owner = ?4, notes = ?5,
                 version = version + 1, updated_by = ?6, updated_at = ?7 WHERE id = ?8",
            params![name, domain, phone, owner, notes, actor, now(), id],
        )
        .map_err(|e| {
            dup(
                e,
                format!(
                    "organization with domain {}",
                    domain.clone().unwrap_or_default()
                ),
            )
        })?;
        record(
            &tx,
            actor,
            "org.updated",
            "org",
            Some(id),
            json!({ "name": name, "domain": domain }),
        )?;
        tx.commit()?;
        self.org_get(id)
    }

    pub fn org_get(&self, id: i64) -> Result<Org> {
        self.conn
            .query_row(
                &format!("SELECT {ORG_COLS} FROM organizations WHERE id = ?1"),
                [id],
                org_row,
            )
            .optional()?
            .ok_or_else(|| CrmError::NotFound(format!("organization {id}")))
    }

    pub fn org_by_domain(&self, domain: &str) -> Result<Option<Org>> {
        self.conn
            .query_row(
                &format!("SELECT {ORG_COLS} FROM organizations WHERE domain = ?1"),
                [domain.trim().to_lowercase()],
                org_row,
            )
            .optional()
            .map_err(CrmError::from)
    }

    /// Name contains `query` (case-insensitive) or domain equals it.
    pub fn org_find(&self, query: &str) -> Result<Vec<Org>> {
        let q = query.trim().to_lowercase();
        let mut st = self.conn.prepare(&format!(
            "SELECT {ORG_COLS} FROM organizations WHERE instr(lower(name), ?1) > 0 OR domain = ?1 ORDER BY name"
        ))?;
        let rows = st.query_map([q], org_row)?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .map_err(CrmError::from)
    }

    pub fn org_list(&self) -> Result<Vec<Org>> {
        let mut st = self.conn.prepare(&format!(
            "SELECT {ORG_COLS} FROM organizations ORDER BY name"
        ))?;
        let rows = st.query_map([], org_row)?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .map_err(CrmError::from)
    }

    // ---------- contacts ----------

    fn contact_names(first: &str, last: &str) -> Result<(String, String)> {
        let f = first.trim().to_string();
        let l = last.trim().to_string();
        if f.is_empty() && l.is_empty() {
            return invalid("a contact needs a first or last name");
        }
        if f.chars().count() > 120 || l.chars().count() > 120 {
            return invalid("names are at most 120 characters");
        }
        Ok((f, l))
    }

    pub fn contact_add(&mut self, c: &NewContact, actor: &str) -> Result<Contact> {
        let (first, last) = Self::contact_names(&c.first_name, &c.last_name)?;
        let email = norm_email(c.email.as_deref())?;
        let phone = opt_text("phone", c.phone.as_deref(), 40)?;
        let role = opt_text("role", c.role.as_deref(), 80)?;
        let source = text("source", &c.source, 0, 80)?;
        let owner = self.check_owner(c.owner.as_deref())?;
        let org_id = match c.org_id {
            Some(id) => Some(self.org_get(id)?.id),
            None => match email.as_deref().and_then(email_domain) {
                Some(d) => self.org_by_domain(d)?.map(|o| o.id),
                None => None,
            },
        };
        let t = now();
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO contacts (org_id, first_name, last_name, role, email, phone, owner, source, lawful_basis, notes, updated_by, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?12)",
            params![org_id, first, last, role, email, phone, owner, source, c.lawful_basis.as_str(), c.notes, actor, t],
        )
        .map_err(|e| dup(e, format!("contact with e-mail {}", email.clone().unwrap_or_default())))?;
        let id = tx.last_insert_rowid();
        record(
            &tx,
            actor,
            "contact.added",
            "contact",
            Some(id),
            json!({ "name": format!("{first} {last}").trim(), "email": email, "org_id": org_id }),
        )?;
        tx.commit()?;
        self.contact_get(id)
    }

    pub fn contact_update(
        &mut self,
        id: i64,
        version: i64,
        p: &ContactPatch,
        actor: &str,
    ) -> Result<Contact> {
        let cur = self.contact_get(id)?;
        if cur.version != version {
            return Err(stale(&cur, &cur.updated_by));
        }
        let (first, last) = Self::contact_names(
            p.first_name.as_deref().unwrap_or(&cur.first_name),
            p.last_name.as_deref().unwrap_or(&cur.last_name),
        )?;
        let org_id = match p.org_id {
            Some(Some(o)) => Some(self.org_get(o)?.id),
            Some(None) => None,
            None => cur.org_id,
        };
        let role = match &p.role {
            Some(v) => opt_text("role", v.as_deref(), 80)?,
            None => cur.role.clone(),
        };
        let email = match &p.email {
            Some(v) => norm_email(v.as_deref())?,
            None => cur.email.clone(),
        };
        let phone = match &p.phone {
            Some(v) => opt_text("phone", v.as_deref(), 40)?,
            None => cur.phone.clone(),
        };
        let owner = match &p.owner {
            Some(v) => self.check_owner(v.as_deref())?,
            None => cur.owner.clone(),
        };
        let source = match &p.source {
            Some(s) => text("source", s, 0, 80)?,
            None => cur.source.clone(),
        };
        let basis = p.lawful_basis.unwrap_or(cur.lawful_basis);
        let notes = p.notes.clone().unwrap_or_else(|| cur.notes.clone());
        let tx = self.conn.transaction()?;
        tx.execute(
            "UPDATE contacts SET org_id = ?1, first_name = ?2, last_name = ?3, role = ?4, email = ?5, phone = ?6,
                 owner = ?7, source = ?8, lawful_basis = ?9, notes = ?10,
                 version = version + 1, updated_by = ?11, updated_at = ?12 WHERE id = ?13",
            params![org_id, first, last, role, email, phone, owner, source, basis.as_str(), notes, actor, now(), id],
        )
        .map_err(|e| dup(e, format!("contact with e-mail {}", email.clone().unwrap_or_default())))?;
        record(
            &tx,
            actor,
            "contact.updated",
            "contact",
            Some(id),
            json!({ "name": format!("{first} {last}").trim(), "email": email, "org_id": org_id }),
        )?;
        tx.commit()?;
        self.contact_get(id)
    }

    pub fn contact_get(&self, id: i64) -> Result<Contact> {
        self.conn
            .query_row(
                &format!("SELECT {CONTACT_COLS} FROM contacts WHERE id = ?1"),
                [id],
                contact_row,
            )
            .optional()?
            .ok_or_else(|| CrmError::NotFound(format!("contact {id}")))
    }

    pub fn contact_by_email(&self, email: &str) -> Result<Option<Contact>> {
        self.conn
            .query_row(
                &format!("SELECT {CONTACT_COLS} FROM contacts WHERE email = ?1"),
                [email.trim().to_lowercase()],
                contact_row,
            )
            .optional()
            .map_err(CrmError::from)
    }

    pub fn contact_list(&self, org_id: Option<i64>) -> Result<Vec<Contact>> {
        let mut st = self.conn.prepare(&format!(
            "SELECT {CONTACT_COLS} FROM contacts WHERE ?1 IS NULL OR org_id = ?1 ORDER BY last_name, first_name"
        ))?;
        let rows = st.query_map([org_id], contact_row)?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .map_err(CrmError::from)
    }
}
