//! Activities (calls, meetings, tasks, e-mails, notes), due filters, the
//! "no next activity" rule, and bulk reassignment.

use crate::people::text;
use crate::{invalid, now, record, stale, Crm, CrmError, Result};
use chrono::{Duration, Local, NaiveDate, NaiveTime};
use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::str::FromStr;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ActivityKind {
    Call,
    Meeting,
    #[default]
    Task,
    Email,
    Note,
}

impl ActivityKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ActivityKind::Call => "call",
            ActivityKind::Meeting => "meeting",
            ActivityKind::Task => "task",
            ActivityKind::Email => "email",
            ActivityKind::Note => "note",
        }
    }
}

impl FromStr for ActivityKind {
    type Err = CrmError;
    fn from_str(s: &str) -> Result<Self> {
        match s {
            "call" => Ok(ActivityKind::Call),
            "meeting" => Ok(ActivityKind::Meeting),
            "task" => Ok(ActivityKind::Task),
            "email" => Ok(ActivityKind::Email),
            "note" => Ok(ActivityKind::Note),
            other => invalid(format!(
                "activity kind {other:?}: use call, meeting, task, email or note"
            )),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Activity {
    pub id: i64,
    pub kind: ActivityKind,
    pub subject: String,
    pub due_date: Option<NaiveDate>,
    pub due_time: Option<String>,
    pub duration_min: Option<i64>,
    pub done: bool,
    pub done_on: Option<NaiveDate>,
    pub owner: Option<String>,
    pub deal_id: Option<i64>,
    pub contact_id: Option<i64>,
    pub org_id: Option<i64>,
    pub lead_id: Option<i64>,
    pub notes: String,
    pub version: i64,
    pub updated_by: String,
}

#[derive(Debug, Clone, Default)]
pub struct NewActivity {
    pub kind: ActivityKind,
    pub subject: String,
    pub due_date: Option<NaiveDate>,
    pub due_time: Option<String>,
    pub duration_min: Option<i64>,
    pub owner: Option<String>,
    pub deal_id: Option<i64>,
    pub contact_id: Option<i64>,
    pub org_id: Option<i64>,
    pub lead_id: Option<i64>,
    pub notes: String,
}

#[derive(Debug, Clone, Default)]
pub struct ActivityPatch {
    pub kind: Option<ActivityKind>,
    pub subject: Option<String>,
    pub due_date: Option<Option<NaiveDate>>,
    pub due_time: Option<Option<String>>,
    pub duration_min: Option<Option<i64>>,
    pub owner: Option<Option<String>>,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Due {
    Today,
    Overdue,
    /// Today and the next six days.
    Week,
    #[default]
    All,
}

impl FromStr for Due {
    type Err = CrmError;
    fn from_str(s: &str) -> Result<Self> {
        match s {
            "today" => Ok(Due::Today),
            "overdue" => Ok(Due::Overdue),
            "week" => Ok(Due::Week),
            "all" => Ok(Due::All),
            other => invalid(format!("due {other:?}: use today, overdue, week or all")),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ActivityFilter {
    pub owner: Option<String>,
    pub due: Due,
    pub include_done: bool,
    pub deal_id: Option<i64>,
    pub contact_id: Option<i64>,
    pub org_id: Option<i64>,
    pub lead_id: Option<i64>,
}

fn iso(d: NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

fn date(s: Option<String>) -> Option<NaiveDate> {
    s.and_then(|s| NaiveDate::parse_from_str(&s, "%Y-%m-%d").ok())
}

fn valid_time(t: Option<&str>) -> Result<Option<String>> {
    match t.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(s) => NaiveTime::parse_from_str(s, "%H:%M")
            .map(|t| Some(t.format("%H:%M").to_string()))
            .map_err(|_| CrmError::Invalid(format!("time {s:?}: use HH:MM"))),
    }
}

fn valid_duration(m: Option<i64>) -> Result<Option<i64>> {
    match m {
        Some(n) if !(1..=1440).contains(&n) => invalid("duration is 1-1440 minutes"),
        other => Ok(other),
    }
}

const ACT_COLS: &str = "id, kind, subject, due_date, due_time, duration_min, done, done_on, owner, deal_id, contact_id, org_id, lead_id, notes, version, updated_by";

fn act_row(r: &Row<'_>) -> rusqlite::Result<Activity> {
    let kind: String = r.get(1)?;
    Ok(Activity {
        id: r.get(0)?,
        kind: kind.parse().unwrap_or_default(),
        subject: r.get(2)?,
        due_date: date(r.get(3)?),
        due_time: r.get(4)?,
        duration_min: r.get(5)?,
        done: r.get(6)?,
        done_on: date(r.get(7)?),
        owner: r.get(8)?,
        deal_id: r.get(9)?,
        contact_id: r.get(10)?,
        org_id: r.get(11)?,
        lead_id: r.get(12)?,
        notes: r.get(13)?,
        version: r.get(14)?,
        updated_by: r.get(15)?,
    })
}

impl Crm {
    pub fn activity_add(&mut self, a: &NewActivity, actor: &str) -> Result<Activity> {
        if a.deal_id.is_none()
            && a.contact_id.is_none()
            && a.org_id.is_none()
            && a.lead_id.is_none()
        {
            return invalid("an activity needs a deal, contact, organization or lead");
        }
        if let Some(id) = a.deal_id {
            self.deal_get(id)?;
        }
        if let Some(id) = a.contact_id {
            self.contact_get(id)?;
        }
        if let Some(id) = a.org_id {
            self.org_get(id)?;
        }
        if let Some(id) = a.lead_id {
            self.lead_get(id)?;
        }
        let subject = text("subject", &a.subject, 1, 200)?;
        let time = valid_time(a.due_time.as_deref())?;
        let duration = valid_duration(a.duration_min)?;
        let owner = self.check_owner(a.owner.as_deref())?;
        let is_note = a.kind == ActivityKind::Note;
        let done_on = is_note.then(|| iso(Local::now().date_naive()));
        let t = now();
        let tx = self.conn.savepoint()?;
        tx.execute(
            "INSERT INTO activities (kind, subject, due_date, due_time, duration_min, done, done_on, owner, deal_id, contact_id, org_id, lead_id, notes, updated_by, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?15)",
            params![a.kind.as_str(), subject, a.due_date.map(iso), time, duration, is_note, done_on, owner, a.deal_id, a.contact_id, a.org_id, a.lead_id, a.notes, actor, t],
        )?;
        let id = tx.last_insert_rowid();
        record(
            &tx,
            actor,
            "activity.added",
            "activity",
            Some(id),
            json!({ "kind": a.kind.as_str(), "subject": subject, "deal_id": a.deal_id, "contact_id": a.contact_id, "lead_id": a.lead_id }),
        )?;
        tx.commit()?;
        self.activity_get(id)
    }

    fn fresh_activity(&self, id: i64, version: i64) -> Result<Activity> {
        let cur = self.activity_get(id)?;
        if cur.version != version {
            return Err(stale(&cur, &cur.updated_by));
        }
        Ok(cur)
    }

    pub fn activity_update(
        &mut self,
        id: i64,
        version: i64,
        p: &ActivityPatch,
        actor: &str,
    ) -> Result<Activity> {
        let cur = self.fresh_activity(id, version)?;
        let kind = p.kind.unwrap_or(cur.kind);
        let subject = match &p.subject {
            Some(s) => text("subject", s, 1, 200)?,
            None => cur.subject.clone(),
        };
        let due_date = p.due_date.unwrap_or(cur.due_date);
        let due_time = match &p.due_time {
            Some(v) => valid_time(v.as_deref())?,
            None => cur.due_time.clone(),
        };
        let duration = valid_duration(p.duration_min.unwrap_or(cur.duration_min))?;
        let owner = match &p.owner {
            Some(v) => self.check_owner(v.as_deref())?,
            None => cur.owner.clone(),
        };
        let notes = p.notes.clone().unwrap_or_else(|| cur.notes.clone());
        let tx = self.conn.savepoint()?;
        tx.execute(
            "UPDATE activities SET kind = ?1, subject = ?2, due_date = ?3, due_time = ?4, duration_min = ?5, owner = ?6, notes = ?7,
                 version = version + 1, updated_by = ?8, updated_at = ?9 WHERE id = ?10",
            params![kind.as_str(), subject, due_date.map(iso), due_time, duration, owner, notes, actor, now(), id],
        )?;
        record(
            &tx,
            actor,
            "activity.updated",
            "activity",
            Some(id),
            json!({ "kind": kind.as_str(), "subject": subject }),
        )?;
        tx.commit()?;
        self.activity_get(id)
    }

    pub fn activity_done(
        &mut self,
        id: i64,
        version: i64,
        done: bool,
        on: NaiveDate,
        actor: &str,
    ) -> Result<Activity> {
        self.fresh_activity(id, version)?;
        let tx = self.conn.savepoint()?;
        tx.execute(
            "UPDATE activities SET done = ?1, done_on = ?2, version = version + 1, updated_by = ?3, updated_at = ?4 WHERE id = ?5",
            params![done, done.then(|| iso(on)), actor, now(), id],
        )?;
        record(
            &tx,
            actor,
            if done {
                "activity.done"
            } else {
                "activity.undone"
            },
            "activity",
            Some(id),
            json!({}),
        )?;
        tx.commit()?;
        self.activity_get(id)
    }

    pub fn activity_get(&self, id: i64) -> Result<Activity> {
        self.conn
            .query_row(
                &format!("SELECT {ACT_COLS} FROM activities WHERE id = ?1"),
                [id],
                act_row,
            )
            .optional()?
            .ok_or_else(|| CrmError::NotFound(format!("activity {id}")))
    }

    /// Ordered by due date and time; undated last.
    pub fn activity_list(&self, f: &ActivityFilter, today: NaiveDate) -> Result<Vec<Activity>> {
        let t = iso(today);
        let week_end = iso(today + Duration::days(6));
        let (lo, hi, strict_before): (Option<String>, Option<String>, Option<String>) = match f.due
        {
            Due::All => (None, None, None),
            Due::Today => (Some(t.clone()), Some(t), None),
            Due::Week => (Some(t), Some(week_end), None),
            Due::Overdue => (None, None, Some(t)),
        };
        let mut st = self.conn.prepare(&format!(
            "SELECT {ACT_COLS} FROM activities
             WHERE (?1 IS NULL OR owner = ?1) AND (?2 = 1 OR done = 0)
               AND (?3 IS NULL OR deal_id = ?3) AND (?4 IS NULL OR contact_id = ?4)
               AND (?5 IS NULL OR org_id = ?5) AND (?6 IS NULL OR lead_id = ?6)
               AND (?7 IS NULL OR (due_date IS NOT NULL AND due_date >= ?7))
               AND (?8 IS NULL OR (due_date IS NOT NULL AND due_date <= ?8))
               AND (?9 IS NULL OR (due_date IS NOT NULL AND due_date < ?9))
             ORDER BY due_date IS NULL, due_date, due_time IS NULL, due_time, id"
        ))?;
        let rows = st.query_map(
            params![
                f.owner,
                f.include_done,
                f.deal_id,
                f.contact_id,
                f.org_id,
                f.lead_id,
                lo,
                hi,
                strict_before
            ],
            act_row,
        )?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .map_err(CrmError::from)
    }

    /// Open deals without an undone activity dated today or later (an undone
    /// undated activity counts as a next step; an overdue one does not).
    pub fn deals_without_next_activity(&self, today: NaiveDate) -> Result<Vec<i64>> {
        let mut st = self.conn.prepare(
            "SELECT d.id FROM deals d WHERE d.status = 'open' AND NOT EXISTS (
                 SELECT 1 FROM activities a WHERE a.deal_id = d.id AND a.done = 0
                   AND (a.due_date IS NULL OR a.due_date >= ?1))
             ORDER BY d.id",
        )?;
        let rows = st.query_map([iso(today)], |r| r.get(0))?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .map_err(CrmError::from)
    }

    /// Hand open leads, open deals and undone activities from one owner to another.
    pub fn reassign(&mut self, from: &str, to: &str, actor: &str) -> Result<Value> {
        let to = self
            .check_owner(Some(to))?
            .ok_or_else(|| CrmError::Invalid("give the owner to hand over to".into()))?;
        self.owner_get(from)?;
        let t = now();
        let tx = self.conn.savepoint()?;
        let leads = tx.execute(
            "UPDATE leads SET owner = ?1, version = version + 1, updated_by = ?2, updated_at = ?3 WHERE owner = ?4 AND status IN ('new', 'qualified')",
            params![to, actor, t, from],
        )?;
        let deals = tx.execute(
            "UPDATE deals SET owner = ?1, version = version + 1, updated_by = ?2, updated_at = ?3 WHERE owner = ?4 AND status = 'open'",
            params![to, actor, t, from],
        )?;
        let activities = tx.execute(
            "UPDATE activities SET owner = ?1, version = version + 1, updated_by = ?2, updated_at = ?3 WHERE owner = ?4 AND done = 0",
            params![to, actor, t, from],
        )?;
        let out = json!({ "from": from, "to": to, "leads": leads, "deals": deals, "activities": activities });
        record(&tx, actor, "owner.reassigned", "owner", None, out.clone())?;
        tx.commit()?;
        Ok(out)
    }
}
