//! Pipelines, stages, deals, stage history and the board.

use crate::people::text;
use crate::{invalid, now, record, stale, Crm, CrmError, Result};
use chrono::NaiveDate;
use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::str::FromStr;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Stage {
    pub id: i64,
    pub pipeline_id: i64,
    pub name: String,
    pub position: i64,
    pub probability: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Pipeline {
    pub id: i64,
    pub name: String,
    pub stages: Vec<Stage>,
    /// Task activities on its deals are handed to taskcraft.
    pub send_tasks: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DealStatus {
    Open,
    Won,
    Lost,
}

impl DealStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            DealStatus::Open => "open",
            DealStatus::Won => "won",
            DealStatus::Lost => "lost",
        }
    }
}

impl FromStr for DealStatus {
    type Err = CrmError;
    fn from_str(s: &str) -> Result<Self> {
        match s {
            "open" => Ok(DealStatus::Open),
            "won" => Ok(DealStatus::Won),
            "lost" => Ok(DealStatus::Lost),
            other => invalid(format!("deal status {other:?}: use open, won or lost")),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Deal {
    pub id: i64,
    pub title: String,
    pub pipeline_id: i64,
    pub stage_id: i64,
    pub org_id: Option<i64>,
    pub contact_id: Option<i64>,
    pub value_cents: i64,
    pub currency: String,
    pub expected_close: Option<NaiveDate>,
    pub owner: Option<String>,
    pub status: DealStatus,
    pub lost_reason: Option<String>,
    pub closed_on: Option<NaiveDate>,
    pub commit: bool,
    pub recurring_months: Option<i64>,
    pub version: i64,
    pub updated_by: String,
}

#[derive(Debug, Clone, Default)]
pub struct NewDeal {
    pub title: String,
    pub pipeline_id: Option<i64>,
    pub stage_id: Option<i64>,
    pub org_id: Option<i64>,
    pub contact_id: Option<i64>,
    pub value_cents: i64,
    pub currency: Option<String>,
    pub expected_close: Option<NaiveDate>,
    pub owner: Option<String>,
    pub recurring_months: Option<i64>,
}

#[derive(Debug, Clone, Default)]
pub struct DealPatch {
    pub title: Option<String>,
    pub org_id: Option<Option<i64>>,
    pub contact_id: Option<Option<i64>>,
    pub value_cents: Option<i64>,
    pub currency: Option<String>,
    pub expected_close: Option<Option<NaiveDate>>,
    pub owner: Option<Option<String>>,
    pub commit: Option<bool>,
    pub recurring_months: Option<Option<i64>>,
}

#[derive(Debug, Clone, Default)]
pub struct DealFilter {
    pub pipeline_id: Option<i64>,
    pub stage_id: Option<i64>,
    pub owner: Option<String>,
    pub status: Option<DealStatus>,
    pub org_id: Option<i64>,
    pub contact_id: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StageChange {
    pub deal_id: i64,
    pub from_stage: Option<i64>,
    pub to_stage: i64,
    pub at: String,
    pub actor: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Column {
    pub stage: Stage,
    pub deals: Vec<Deal>,
    /// Sum of EUR deal values in cents.
    pub total_cents: i64,
    /// Sum of EUR value x stage probability, rounded per deal.
    pub weighted_cents: i64,
    /// Deals in other currencies: shown, not counted in the totals.
    pub other_currency_count: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Board {
    pub pipeline: Pipeline,
    pub columns: Vec<Column>,
}

/// value x probability / 100, half away from zero (values are never negative).
pub fn weighted(value_cents: i64, probability: u8) -> i64 {
    (value_cents.saturating_mul(i64::from(probability)) + 50) / 100
}

pub(crate) fn valid_currency(c: Option<&str>) -> Result<String> {
    let c = c.map(str::trim).filter(|s| !s.is_empty()).unwrap_or("EUR");
    if c.len() == 3 && c.bytes().all(|b| b.is_ascii_uppercase()) {
        Ok(c.to_string())
    } else {
        invalid(format!("currency {c:?}: three capital letters, e.g. EUR"))
    }
}

pub(crate) fn valid_value(cents: i64) -> Result<i64> {
    if cents < 0 {
        invalid("deal value cannot be negative")
    } else {
        Ok(cents)
    }
}

fn valid_probability(p: u8) -> Result<u8> {
    if p <= 100 {
        Ok(p)
    } else {
        invalid("probability is 0-100")
    }
}

fn valid_recurring(m: Option<i64>) -> Result<Option<i64>> {
    match m {
        Some(n) if !(1..=120).contains(&n) => invalid("recurring months are 1-120"),
        other => Ok(other),
    }
}

fn date(s: Option<String>) -> Option<NaiveDate> {
    s.and_then(|s| NaiveDate::parse_from_str(&s, "%Y-%m-%d").ok())
}

fn iso(d: Option<NaiveDate>) -> Option<String> {
    d.map(|d| d.format("%Y-%m-%d").to_string())
}

const DEAL_COLS: &str = "id, title, pipeline_id, stage_id, org_id, contact_id, value_cents, currency, expected_close, owner, status, lost_reason, closed_on, is_commit, recurring_months, version, updated_by";

pub(crate) fn deal_row(r: &Row<'_>) -> rusqlite::Result<Deal> {
    let status: String = r.get(10)?;
    Ok(Deal {
        id: r.get(0)?,
        title: r.get(1)?,
        pipeline_id: r.get(2)?,
        stage_id: r.get(3)?,
        org_id: r.get(4)?,
        contact_id: r.get(5)?,
        value_cents: r.get(6)?,
        currency: r.get(7)?,
        expected_close: date(r.get(8)?),
        owner: r.get(9)?,
        status: status.parse().unwrap_or(DealStatus::Open),
        lost_reason: r.get(11)?,
        closed_on: date(r.get(12)?),
        commit: r.get(13)?,
        recurring_months: r.get(14)?,
        version: r.get(15)?,
        updated_by: r.get(16)?,
    })
}

fn stage_row(r: &Row<'_>) -> rusqlite::Result<Stage> {
    Ok(Stage {
        id: r.get(0)?,
        pipeline_id: r.get(1)?,
        name: r.get(2)?,
        position: r.get(3)?,
        probability: r.get(4)?,
    })
}

impl Crm {
    /// Creates the "Sales" pipeline on a database that has none.
    pub(crate) fn seed_default_pipeline(&mut self) -> Result<()> {
        let n: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM pipelines", [], |r| r.get(0))?;
        if n == 0 {
            self.pipeline_add(
                "Sales",
                &[
                    ("Lead in", 10),
                    ("Contact made", 20),
                    ("Proposal", 50),
                    ("Negotiation", 75),
                    ("Commit", 90),
                ],
                "system",
            )?;
        }
        Ok(())
    }

    // ---------- pipelines and stages ----------

    pub fn pipeline_add(
        &mut self,
        name: &str,
        stages: &[(&str, u8)],
        actor: &str,
    ) -> Result<Pipeline> {
        let name = text("pipeline name", name, 1, 80)?;
        if stages.is_empty() {
            return invalid("a pipeline needs at least one stage");
        }
        let mut clean = Vec::with_capacity(stages.len());
        for (s, p) in stages {
            clean.push((text("stage name", s, 1, 80)?, valid_probability(*p)?));
        }
        let tx = self.conn.savepoint()?;
        let pos: i64 = tx.query_row(
            "SELECT COALESCE(MAX(position), -1) + 1 FROM pipelines",
            [],
            |r| r.get(0),
        )?;
        tx.execute(
            "INSERT INTO pipelines (name, position) VALUES (?1, ?2)",
            params![name, pos],
        )
        .map_err(|e| match e {
            rusqlite::Error::SqliteFailure(f, _)
                if f.code == rusqlite::ErrorCode::ConstraintViolation =>
            {
                CrmError::Invalid(format!("pipeline {name:?} already exists"))
            }
            other => CrmError::from(other),
        })?;
        let id = tx.last_insert_rowid();
        for (i, (s, p)) in clean.iter().enumerate() {
            tx.execute(
                "INSERT INTO stages (pipeline_id, name, position, probability) VALUES (?1, ?2, ?3, ?4)",
                params![id, s, i as i64, p],
            )?;
        }
        record(
            &tx,
            actor,
            "pipeline.added",
            "pipeline",
            Some(id),
            json!({ "name": name, "stages": clean }),
        )?;
        tx.commit()?;
        self.pipeline_get(id)
    }

    pub fn pipeline_get(&self, id: i64) -> Result<Pipeline> {
        let (name, send_tasks): (String, bool) = self
            .conn
            .query_row(
                "SELECT name, send_tasks FROM pipelines WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
            .ok_or_else(|| CrmError::NotFound(format!("pipeline {id}")))?;
        Ok(Pipeline {
            id,
            name,
            stages: self.stages_of(id)?,
            send_tasks,
        })
    }

    /// Hand task activities of this pipeline's deals to taskcraft (or stop).
    pub fn pipeline_set_send_tasks(&mut self, id: i64, on: bool, actor: &str) -> Result<Pipeline> {
        self.pipeline_get(id)?;
        let tx = self.conn.savepoint()?;
        tx.execute(
            "UPDATE pipelines SET send_tasks = ?1 WHERE id = ?2",
            params![on, id],
        )?;
        record(
            &tx,
            actor,
            "pipeline.send_tasks",
            "pipeline",
            Some(id),
            json!({ "on": on }),
        )?;
        tx.commit()?;
        self.pipeline_get(id)
    }

    fn stages_of(&self, pipeline_id: i64) -> Result<Vec<Stage>> {
        let mut st = self.conn.prepare(
            "SELECT id, pipeline_id, name, position, probability FROM stages WHERE pipeline_id = ?1 ORDER BY position, id",
        )?;
        let rows = st.query_map([pipeline_id], stage_row)?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .map_err(CrmError::from)
    }

    pub fn pipeline_list(&self) -> Result<Vec<Pipeline>> {
        let ids: Vec<i64> = {
            let mut st = self
                .conn
                .prepare("SELECT id FROM pipelines ORDER BY position, id")?;
            let rows = st.query_map([], |r| r.get(0))?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        ids.into_iter().map(|id| self.pipeline_get(id)).collect()
    }

    pub fn stage_get(&self, id: i64) -> Result<Stage> {
        self.conn
            .query_row(
                "SELECT id, pipeline_id, name, position, probability FROM stages WHERE id = ?1",
                [id],
                stage_row,
            )
            .optional()?
            .ok_or_else(|| CrmError::NotFound(format!("stage {id}")))
    }

    /// Rewrite positions 0..n in the given order.
    fn renumber(tx: &rusqlite::Connection, ids: &[i64]) -> Result<()> {
        for (i, id) in ids.iter().enumerate() {
            tx.execute(
                "UPDATE stages SET position = ?1 WHERE id = ?2",
                params![i as i64, id],
            )?;
        }
        Ok(())
    }

    pub fn stage_add(
        &mut self,
        pipeline_id: i64,
        name: &str,
        probability: u8,
        position: Option<i64>,
        actor: &str,
    ) -> Result<Stage> {
        let p = self.pipeline_get(pipeline_id)?;
        let name = text("stage name", name, 1, 80)?;
        let probability = valid_probability(probability)?;
        let mut order: Vec<i64> = p.stages.iter().map(|s| s.id).collect();
        let tx = self.conn.savepoint()?;
        tx.execute(
            "INSERT INTO stages (pipeline_id, name, position, probability) VALUES (?1, ?2, 0, ?3)",
            params![pipeline_id, name, probability],
        )?;
        let id = tx.last_insert_rowid();
        let at = position
            .map(|x| usize::try_from(x.max(0)).unwrap_or(0).min(order.len()))
            .unwrap_or(order.len());
        order.insert(at, id);
        Self::renumber(&tx, &order)?;
        record(
            &tx,
            actor,
            "stage.added",
            "stage",
            Some(id),
            json!({ "pipeline_id": pipeline_id, "name": name, "probability": probability }),
        )?;
        tx.commit()?;
        self.stage_get(id)
    }

    pub fn stage_update(
        &mut self,
        stage_id: i64,
        name: Option<&str>,
        probability: Option<u8>,
        position: Option<i64>,
        actor: &str,
    ) -> Result<Stage> {
        let cur = self.stage_get(stage_id)?;
        let name = match name {
            Some(n) => text("stage name", n, 1, 80)?,
            None => cur.name.clone(),
        };
        let probability = valid_probability(probability.unwrap_or(cur.probability))?;
        let mut order: Vec<i64> = self
            .stages_of(cur.pipeline_id)?
            .iter()
            .map(|s| s.id)
            .filter(|id| *id != stage_id)
            .collect();
        let tx = self.conn.savepoint()?;
        tx.execute(
            "UPDATE stages SET name = ?1, probability = ?2 WHERE id = ?3",
            params![name, probability, stage_id],
        )?;
        if let Some(pos) = position {
            let at = usize::try_from(pos.max(0)).unwrap_or(0).min(order.len());
            order.insert(at, stage_id);
            Self::renumber(&tx, &order)?;
        }
        record(
            &tx,
            actor,
            "stage.updated",
            "stage",
            Some(stage_id),
            json!({ "name": name, "probability": probability, "position": position }),
        )?;
        tx.commit()?;
        self.stage_get(stage_id)
    }

    pub fn stage_delete(&mut self, stage_id: i64, actor: &str) -> Result<()> {
        let cur = self.stage_get(stage_id)?;
        let deals: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM deals WHERE stage_id = ?1",
            [stage_id],
            |r| r.get(0),
        )?;
        if deals > 0 {
            return invalid(format!(
                "stage {:?} has deals ({deals}); move them first",
                cur.name
            ));
        }
        let moves: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM deal_stage_history WHERE to_stage = ?1 OR from_stage = ?1",
            [stage_id],
            |r| r.get(0),
        )?;
        if moves > 0 {
            return invalid(format!(
                "stage {:?} is in the stage history of {moves} deal moves; rename it instead of deleting",
                cur.name
            ));
        }
        let siblings = self.stages_of(cur.pipeline_id)?;
        if siblings.len() <= 1 {
            return invalid(format!("{:?} is the last stage of its pipeline", cur.name));
        }
        let order: Vec<i64> = siblings
            .iter()
            .map(|s| s.id)
            .filter(|id| *id != stage_id)
            .collect();
        let tx = self.conn.savepoint()?;
        tx.execute("DELETE FROM stages WHERE id = ?1", [stage_id])?;
        Self::renumber(&tx, &order)?;
        record(
            &tx,
            actor,
            "stage.deleted",
            "stage",
            Some(stage_id),
            json!({ "name": cur.name }),
        )?;
        tx.commit()?;
        Ok(())
    }

    // ---------- deals ----------

    fn check_links(&self, org_id: Option<i64>, contact_id: Option<i64>) -> Result<()> {
        if let Some(o) = org_id {
            self.org_get(o)?;
        }
        if let Some(c) = contact_id {
            self.contact_get(c)?;
        }
        Ok(())
    }

    pub fn deal_add(&mut self, d: &NewDeal, actor: &str) -> Result<Deal> {
        let title = text("deal title", &d.title, 1, 200)?;
        let value = valid_value(d.value_cents)?;
        let currency = valid_currency(d.currency.as_deref())?;
        let recurring = valid_recurring(d.recurring_months)?;
        let owner = self.check_owner(d.owner.as_deref())?;
        self.check_links(d.org_id, d.contact_id)?;
        let (pipeline_id, stage_id) = match (d.pipeline_id, d.stage_id) {
            (_, Some(s)) => {
                let st = self.stage_get(s)?;
                if d.pipeline_id.is_some_and(|p| p != st.pipeline_id) {
                    return invalid("that stage belongs to another pipeline");
                }
                (st.pipeline_id, s)
            }
            (Some(p), None) => {
                let pl = self.pipeline_get(p)?;
                let first = pl
                    .stages
                    .first()
                    .ok_or_else(|| CrmError::Invalid("pipeline has no stages".into()))?;
                (p, first.id)
            }
            (None, None) => {
                let pl = self
                    .pipeline_list()?
                    .into_iter()
                    .next()
                    .ok_or_else(|| CrmError::Invalid("no pipeline exists".into()))?;
                let first = pl
                    .stages
                    .first()
                    .ok_or_else(|| CrmError::Invalid("pipeline has no stages".into()))?;
                (pl.id, first.id)
            }
        };
        let t = now();
        let tx = self.conn.savepoint()?;
        tx.execute(
            "INSERT INTO deals (title, pipeline_id, stage_id, org_id, contact_id, value_cents, currency, expected_close, owner, recurring_months, updated_by, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?12)",
            params![title, pipeline_id, stage_id, d.org_id, d.contact_id, value, currency, iso(d.expected_close), owner, recurring, actor, t],
        )?;
        let id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO deal_stage_history (deal_id, from_stage, to_stage, at, actor) VALUES (?1, NULL, ?2, ?3, ?4)",
            params![id, stage_id, t, actor],
        )?;
        record(
            &tx,
            actor,
            "deal.added",
            "deal",
            Some(id),
            json!({ "title": title, "value_cents": value, "currency": currency, "stage_id": stage_id, "contact_id": d.contact_id }),
        )?;
        tx.commit()?;
        self.deal_get(id)
    }

    fn fresh_deal(&self, id: i64, version: i64) -> Result<Deal> {
        let cur = self.deal_get(id)?;
        if cur.version != version {
            return Err(stale(&cur, &cur.updated_by));
        }
        Ok(cur)
    }

    pub fn deal_update(
        &mut self,
        id: i64,
        version: i64,
        p: &DealPatch,
        actor: &str,
    ) -> Result<Deal> {
        let cur = self.fresh_deal(id, version)?;
        let title = match &p.title {
            Some(t) => text("deal title", t, 1, 200)?,
            None => cur.title.clone(),
        };
        let org_id = p.org_id.unwrap_or(cur.org_id);
        let contact_id = p.contact_id.unwrap_or(cur.contact_id);
        self.check_links(org_id, contact_id)?;
        let value = valid_value(p.value_cents.unwrap_or(cur.value_cents))?;
        let currency = valid_currency(Some(p.currency.as_deref().unwrap_or(&cur.currency)))?;
        let expected = p.expected_close.unwrap_or(cur.expected_close);
        let owner = match &p.owner {
            Some(v) => self.check_owner(v.as_deref())?,
            None => cur.owner.clone(),
        };
        let commit = p.commit.unwrap_or(cur.commit);
        let recurring = valid_recurring(p.recurring_months.unwrap_or(cur.recurring_months))?;
        let tx = self.conn.savepoint()?;
        tx.execute(
            "UPDATE deals SET title = ?1, org_id = ?2, contact_id = ?3, value_cents = ?4, currency = ?5, expected_close = ?6,
                 owner = ?7, is_commit = ?8, recurring_months = ?9, version = version + 1, updated_by = ?10, updated_at = ?11 WHERE id = ?12",
            params![title, org_id, contact_id, value, currency, iso(expected), owner, commit, recurring, actor, now(), id],
        )?;
        record(
            &tx,
            actor,
            "deal.updated",
            "deal",
            Some(id),
            json!({ "title": title, "value_cents": value, "currency": currency, "owner": owner, "contact_id": contact_id }),
        )?;
        tx.commit()?;
        self.deal_get(id)
    }

    pub fn deal_move(&mut self, id: i64, version: i64, stage_id: i64, actor: &str) -> Result<Deal> {
        let cur = self.fresh_deal(id, version)?;
        if cur.status != DealStatus::Open {
            return invalid(format!(
                "deal {id} is {}; reopen it first",
                cur.status.as_str()
            ));
        }
        let st = self.stage_get(stage_id)?;
        if st.pipeline_id != cur.pipeline_id {
            return invalid("that stage belongs to another pipeline");
        }
        if st.id == cur.stage_id {
            return Ok(cur);
        }
        let t = now();
        let tx = self.conn.savepoint()?;
        tx.execute(
            "UPDATE deals SET stage_id = ?1, version = version + 1, updated_by = ?2, updated_at = ?3 WHERE id = ?4",
            params![stage_id, actor, t, id],
        )?;
        tx.execute(
            "INSERT INTO deal_stage_history (deal_id, from_stage, to_stage, at, actor) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![id, cur.stage_id, stage_id, t, actor],
        )?;
        record(
            &tx,
            actor,
            "deal.moved",
            "deal",
            Some(id),
            json!({ "from": cur.stage_id, "to": stage_id }),
        )?;
        tx.commit()?;
        self.deal_get(id)
    }

    fn close(
        &mut self,
        id: i64,
        version: i64,
        status: DealStatus,
        reason: Option<String>,
        on: NaiveDate,
        actor: &str,
    ) -> Result<Deal> {
        let cur = self.fresh_deal(id, version)?;
        if cur.status != DealStatus::Open {
            return invalid(format!("deal {id} is already {}", cur.status.as_str()));
        }
        let tx = self.conn.savepoint()?;
        tx.execute(
            "UPDATE deals SET status = ?1, lost_reason = ?2, closed_on = ?3, version = version + 1, updated_by = ?4, updated_at = ?5 WHERE id = ?6",
            params![status.as_str(), reason, iso(Some(on)), actor, now(), id],
        )?;
        let kind = if status == DealStatus::Won {
            "deal.won"
        } else {
            "deal.lost"
        };
        record(
            &tx,
            actor,
            kind,
            "deal",
            Some(id),
            json!({ "reason": reason, "on": iso(Some(on)), "value_cents": cur.value_cents, "currency": cur.currency }),
        )?;
        tx.commit()?;
        self.deal_get(id)
    }

    pub fn deal_win(&mut self, id: i64, version: i64, on: NaiveDate, actor: &str) -> Result<Deal> {
        self.close(id, version, DealStatus::Won, None, on, actor)
    }

    pub fn deal_lose(
        &mut self,
        id: i64,
        version: i64,
        reason: &str,
        on: NaiveDate,
        actor: &str,
    ) -> Result<Deal> {
        let reason = text("lost reason", reason, 3, 200)?;
        self.close(id, version, DealStatus::Lost, Some(reason), on, actor)
    }

    pub fn deal_reopen(&mut self, id: i64, version: i64, actor: &str) -> Result<Deal> {
        let cur = self.fresh_deal(id, version)?;
        if cur.status == DealStatus::Open {
            return invalid(format!("deal {id} is already open"));
        }
        let tx = self.conn.savepoint()?;
        tx.execute(
            "UPDATE deals SET status = 'open', lost_reason = NULL, closed_on = NULL, version = version + 1, updated_by = ?1, updated_at = ?2 WHERE id = ?3",
            params![actor, now(), id],
        )?;
        record(
            &tx,
            actor,
            "deal.reopened",
            "deal",
            Some(id),
            json!({ "was": cur.status.as_str() }),
        )?;
        tx.commit()?;
        self.deal_get(id)
    }

    pub fn deal_get(&self, id: i64) -> Result<Deal> {
        self.conn
            .query_row(
                &format!("SELECT {DEAL_COLS} FROM deals WHERE id = ?1"),
                [id],
                deal_row,
            )
            .optional()?
            .ok_or_else(|| CrmError::NotFound(format!("deal {id}")))
    }

    pub fn deal_list(&self, f: &DealFilter) -> Result<Vec<Deal>> {
        let mut st = self.conn.prepare(&format!(
            "SELECT {DEAL_COLS} FROM deals
             WHERE (?1 IS NULL OR pipeline_id = ?1) AND (?2 IS NULL OR stage_id = ?2) AND (?3 IS NULL OR owner = ?3)
               AND (?4 IS NULL OR status = ?4) AND (?5 IS NULL OR org_id = ?5) AND (?6 IS NULL OR contact_id = ?6)
             ORDER BY id"
        ))?;
        let rows = st.query_map(
            params![
                f.pipeline_id,
                f.stage_id,
                f.owner,
                f.status.map(DealStatus::as_str),
                f.org_id,
                f.contact_id
            ],
            deal_row,
        )?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .map_err(CrmError::from)
    }

    pub fn deal_history(&self, id: i64) -> Result<Vec<StageChange>> {
        self.deal_get(id)?;
        let mut st = self.conn.prepare(
            "SELECT deal_id, from_stage, to_stage, at, actor FROM deal_stage_history WHERE deal_id = ?1 ORDER BY id",
        )?;
        let rows = st.query_map([id], |r| {
            Ok(StageChange {
                deal_id: r.get(0)?,
                from_stage: r.get(1)?,
                to_stage: r.get(2)?,
                at: r.get(3)?,
                actor: r.get(4)?,
            })
        })?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .map_err(CrmError::from)
    }

    /// Open deals of a pipeline by stage, with EUR totals.
    pub fn board(&self, pipeline_id: i64) -> Result<Board> {
        let pipeline = self.pipeline_get(pipeline_id)?;
        let open = self.deal_list(&DealFilter {
            pipeline_id: Some(pipeline_id),
            status: Some(DealStatus::Open),
            ..Default::default()
        })?;
        let columns = pipeline
            .stages
            .iter()
            .map(|s| {
                let deals: Vec<Deal> = open
                    .iter()
                    .filter(|d| d.stage_id == s.id)
                    .cloned()
                    .collect();
                let eur: Vec<&Deal> = deals.iter().filter(|d| d.currency == "EUR").collect();
                Column {
                    stage: s.clone(),
                    total_cents: eur.iter().map(|d| d.value_cents).sum(),
                    weighted_cents: eur
                        .iter()
                        .map(|d| weighted(d.value_cents, s.probability))
                        .sum(),
                    other_currency_count: deals.len() - eur.len(),
                    deals,
                }
            })
            .collect();
        Ok(Board { pipeline, columns })
    }
}
