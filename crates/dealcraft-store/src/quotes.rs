//! Quotes: line items with Austrian VAT rates, a discount in basis points,
//! a validity date and revisions. Totals are computed, never stored.
//!
//! Rules:
//! - Only drafts change (lines, discount, validity, notes). A sent quote is
//!   changed by revising it: a new draft with the same number and the next
//!   revision; the old one becomes `superseded`.
//! - `expired` is computed on read (sent and `valid_until` before today) and
//!   never written, so no background job is needed.
//! - Rounding is half-up per VAT rate group: discount first, then VAT.

use crate::people::text;
use crate::{invalid, now, record, stale, Crm, CrmError, Result};
use chrono::{Datelike, NaiveDate};
use rusqlite::{params, OptionalExtension, Row};
use serde::Serialize;
use serde_json::json;
use std::collections::BTreeMap;
use std::str::FromStr;

/// Austrian VAT rates in percent.
pub const VAT_RATES: [i64; 4] = [0, 10, 13, 20];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum QuoteStatus {
    Draft,
    Sent,
    Accepted,
    Rejected,
    Expired,
    Superseded,
}

impl QuoteStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            QuoteStatus::Draft => "draft",
            QuoteStatus::Sent => "sent",
            QuoteStatus::Accepted => "accepted",
            QuoteStatus::Rejected => "rejected",
            QuoteStatus::Expired => "expired",
            QuoteStatus::Superseded => "superseded",
        }
    }
}

impl FromStr for QuoteStatus {
    type Err = CrmError;
    fn from_str(s: &str) -> Result<Self> {
        match s {
            "draft" => Ok(QuoteStatus::Draft),
            "sent" => Ok(QuoteStatus::Sent),
            "accepted" => Ok(QuoteStatus::Accepted),
            "rejected" => Ok(QuoteStatus::Rejected),
            "expired" => Ok(QuoteStatus::Expired),
            "superseded" => Ok(QuoteStatus::Superseded),
            other => invalid(format!("quote status {other:?}")),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct QuoteLine {
    pub id: i64,
    pub position: i64,
    pub description: String,
    pub qty_milli: i64,
    pub unit_cents: i64,
    pub vat_pct: i64,
    pub net_cents: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NewQuoteLine {
    pub description: String,
    pub qty_milli: i64,
    pub unit_cents: i64,
    pub vat_pct: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct QuoteTotals {
    /// Sum of line nets before the discount.
    pub net_cents: i64,
    pub discount_cents: i64,
    pub vat_cents: i64,
    /// net - discount + vat
    pub gross_cents: i64,
    /// (vat_pct, net after discount, vat), ascending by rate.
    pub by_rate: Vec<(i64, i64, i64)>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Quote {
    pub id: i64,
    pub deal_id: i64,
    pub number: String,
    pub revision: i64,
    pub status: QuoteStatus,
    pub valid_until: Option<NaiveDate>,
    pub discount_bp: i64,
    pub currency: String,
    pub notes: String,
    pub sent_on: Option<NaiveDate>,
    pub decided_on: Option<NaiveDate>,
    pub lines: Vec<QuoteLine>,
    pub totals: QuoteTotals,
    pub version: i64,
    pub updated_by: String,
}

/// n / d rounded half-up; n >= 0, d > 0.
fn half_up(n: i128, d: i128) -> i64 {
    i64::try_from((n * 2 + d) / (2 * d)).unwrap_or(i64::MAX)
}

pub(crate) fn line_net(qty_milli: i64, unit_cents: i64) -> i64 {
    half_up(i128::from(qty_milli) * i128::from(unit_cents), 1000)
}

fn totals_of(lines: impl Iterator<Item = (i64, i64, i64)>, discount_bp: i64) -> QuoteTotals {
    let mut groups: BTreeMap<i64, i64> = BTreeMap::new();
    for (qty, unit, vat) in lines {
        *groups.entry(vat).or_default() += line_net(qty, unit);
    }
    let mut t = QuoteTotals::default();
    for (vat, net) in groups {
        let disc = half_up(i128::from(net) * i128::from(discount_bp), 10_000);
        let after = net - disc;
        let tax = half_up(i128::from(after) * i128::from(vat), 100);
        t.net_cents += net;
        t.discount_cents += disc;
        t.vat_cents += tax;
        t.by_rate.push((vat, after, tax));
    }
    t.gross_cents = t.net_cents - t.discount_cents + t.vat_cents;
    t
}

/// Totals for lines and a discount in basis points (500 = 5 %).
pub fn quote_totals(lines: &[NewQuoteLine], discount_bp: i64) -> QuoteTotals {
    totals_of(
        lines.iter().map(|l| (l.qty_milli, l.unit_cents, l.vat_pct)),
        discount_bp,
    )
}

fn day(s: Option<String>) -> Option<NaiveDate> {
    s.and_then(|s| NaiveDate::parse_from_str(&s, "%Y-%m-%d").ok())
}

fn iso(d: Option<NaiveDate>) -> Option<String> {
    d.map(|d| d.format("%Y-%m-%d").to_string())
}

fn valid_line(l: &NewQuoteLine) -> Result<NewQuoteLine> {
    let description = text("line description", &l.description, 1, 500)?;
    if l.qty_milli <= 0 || l.qty_milli > 1_000_000_000 {
        return invalid("quantity must be above 0 and at most 1.000.000");
    }
    if l.unit_cents < 0 || l.unit_cents > 1_000_000_000_000 {
        return invalid("unit price must be 0 or more and at most 10.000.000.000,00");
    }
    if !VAT_RATES.contains(&l.vat_pct) {
        return invalid(format!("VAT {} %: use 0, 10, 13 or 20", l.vat_pct));
    }
    Ok(NewQuoteLine {
        description,
        ..l.clone()
    })
}

const QUOTE_COLS: &str = "id, deal_id, number, revision, status, valid_until, discount_bp, currency, notes, sent_on, decided_on, version, updated_by";

fn quote_row(r: &Row<'_>) -> rusqlite::Result<Quote> {
    let status: String = r.get(4)?;
    Ok(Quote {
        id: r.get(0)?,
        deal_id: r.get(1)?,
        number: r.get(2)?,
        revision: r.get(3)?,
        status: status.parse().unwrap_or(QuoteStatus::Draft),
        valid_until: day(r.get(5)?),
        discount_bp: r.get(6)?,
        currency: r.get(7)?,
        notes: r.get(8)?,
        sent_on: day(r.get(9)?),
        decided_on: day(r.get(10)?),
        lines: Vec::new(),
        totals: QuoteTotals::default(),
        version: r.get(11)?,
        updated_by: r.get(12)?,
    })
}

impl Crm {
    fn quote_lines(&self, quote_id: i64) -> Result<Vec<QuoteLine>> {
        let mut st = self.conn.prepare(
            "SELECT id, position, description, qty_milli, unit_cents, vat_pct FROM quote_lines WHERE quote_id = ?1 ORDER BY position, id",
        )?;
        let rows = st.query_map([quote_id], |r| {
            let qty: i64 = r.get(3)?;
            let unit: i64 = r.get(4)?;
            Ok(QuoteLine {
                id: r.get(0)?,
                position: r.get(1)?,
                description: r.get(2)?,
                qty_milli: qty,
                unit_cents: unit,
                vat_pct: r.get(5)?,
                net_cents: line_net(qty, unit),
            })
        })?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .map_err(CrmError::from)
    }

    fn complete(&self, mut q: Quote, today: NaiveDate) -> Result<Quote> {
        q.lines = self.quote_lines(q.id)?;
        q.totals = totals_of(
            q.lines
                .iter()
                .map(|l| (l.qty_milli, l.unit_cents, l.vat_pct)),
            q.discount_bp,
        );
        if q.status == QuoteStatus::Sent && q.valid_until.is_some_and(|v| v < today) {
            q.status = QuoteStatus::Expired;
        }
        Ok(q)
    }

    /// One quote with lines and totals; `today` decides `expired`.
    pub fn quote_get(&self, id: i64, today: NaiveDate) -> Result<Quote> {
        let q = self
            .conn
            .query_row(
                &format!("SELECT {QUOTE_COLS} FROM quotes WHERE id = ?1"),
                [id],
                quote_row,
            )
            .optional()?
            .ok_or_else(|| CrmError::NotFound(format!("quote {id}")))?;
        self.complete(q, today)
    }

    /// Quotes of one deal (or all), oldest first.
    pub fn quote_list(&self, deal_id: Option<i64>, today: NaiveDate) -> Result<Vec<Quote>> {
        let mut st = self.conn.prepare(&format!(
            "SELECT {QUOTE_COLS} FROM quotes WHERE (?1 IS NULL OR deal_id = ?1) ORDER BY id"
        ))?;
        let rows = st
            .query_map([deal_id], quote_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter().map(|q| self.complete(q, today)).collect()
    }

    fn fresh_quote(&self, id: i64, version: i64, today: NaiveDate) -> Result<Quote> {
        let cur = self.quote_get(id, today)?;
        if cur.version != version {
            return Err(stale(&cur, &cur.updated_by));
        }
        Ok(cur)
    }

    fn draft_only(q: &Quote) -> Result<()> {
        if q.status != QuoteStatus::Draft {
            return invalid(format!(
                "quote {} rev {} is {}; revise it to change it",
                q.number,
                q.revision,
                q.status.as_str()
            ));
        }
        Ok(())
    }

    fn touch_quote(conn: &rusqlite::Connection, id: i64, actor: &str) -> Result<()> {
        conn.execute(
            "UPDATE quotes SET version = version + 1, updated_by = ?1, updated_at = ?2 WHERE id = ?3",
            params![actor, now(), id],
        )?;
        Ok(())
    }

    /// New draft for a deal, numbered `Q-<year>-<NNN>` per calendar year.
    pub fn quote_create(
        &mut self,
        deal_id: i64,
        valid_until: Option<NaiveDate>,
        today: NaiveDate,
        actor: &str,
    ) -> Result<Quote> {
        let deal = self.deal_get(deal_id)?;
        let prefix = format!("Q-{}-", today.year());
        let tx = self.conn.savepoint()?;
        let last: Option<i64> = tx.query_row(
            "SELECT MAX(CAST(substr(number, ?1) AS INTEGER)) FROM quotes WHERE number LIKE ?2",
            params![
                i64::try_from(prefix.len() + 1).unwrap_or(8),
                format!("{prefix}%")
            ],
            |r| r.get(0),
        )?;
        let number = format!("{prefix}{:03}", last.unwrap_or(0) + 1);
        let t = now();
        tx.execute(
            "INSERT INTO quotes (deal_id, number, revision, status, valid_until, currency, updated_by, created_at, updated_at)
             VALUES (?1, ?2, 1, 'draft', ?3, ?4, ?5, ?6, ?6)",
            params![deal_id, number, iso(valid_until), deal.currency, actor, t],
        )?;
        let id = tx.last_insert_rowid();
        record(
            &tx,
            actor,
            "quote.created",
            "quote",
            Some(id),
            json!({ "deal_id": deal_id, "number": number }),
        )?;
        tx.commit()?;
        self.quote_get(id, today)
    }

    pub fn quote_line_add(
        &mut self,
        id: i64,
        line: &NewQuoteLine,
        version: i64,
        actor: &str,
    ) -> Result<Quote> {
        let today = chrono::Local::now().date_naive();
        let cur = self.fresh_quote(id, version, today)?;
        Self::draft_only(&cur)?;
        let l = valid_line(line)?;
        let pos = cur.lines.iter().map(|l| l.position).max().unwrap_or(0) + 1;
        let tx = self.conn.savepoint()?;
        tx.execute(
            "INSERT INTO quote_lines (quote_id, position, description, qty_milli, unit_cents, vat_pct) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![id, pos, l.description, l.qty_milli, l.unit_cents, l.vat_pct],
        )?;
        Self::touch_quote(&tx, id, actor)?;
        record(
            &tx,
            actor,
            "quote.line_added",
            "quote",
            Some(id),
            json!({ "description": l.description, "qty_milli": l.qty_milli, "unit_cents": l.unit_cents, "vat_pct": l.vat_pct }),
        )?;
        tx.commit()?;
        self.quote_get(id, today)
    }

    pub fn quote_line_remove(
        &mut self,
        id: i64,
        line_id: i64,
        version: i64,
        actor: &str,
    ) -> Result<Quote> {
        let today = chrono::Local::now().date_naive();
        let cur = self.fresh_quote(id, version, today)?;
        Self::draft_only(&cur)?;
        if !cur.lines.iter().any(|l| l.id == line_id) {
            return Err(CrmError::NotFound(format!(
                "line {line_id} on quote {}",
                cur.number
            )));
        }
        let tx = self.conn.savepoint()?;
        tx.execute("DELETE FROM quote_lines WHERE id = ?1", [line_id])?;
        Self::touch_quote(&tx, id, actor)?;
        record(
            &tx,
            actor,
            "quote.line_removed",
            "quote",
            Some(id),
            json!({ "line_id": line_id }),
        )?;
        tx.commit()?;
        self.quote_get(id, today)
    }

    /// Change discount (basis points), validity (inner None clears) or notes
    /// of a draft.
    pub fn quote_set(
        &mut self,
        id: i64,
        discount_bp: Option<i64>,
        valid_until: Option<Option<NaiveDate>>,
        notes: Option<String>,
        version: i64,
        actor: &str,
    ) -> Result<Quote> {
        let today = chrono::Local::now().date_naive();
        let cur = self.fresh_quote(id, version, today)?;
        Self::draft_only(&cur)?;
        let disc = discount_bp.unwrap_or(cur.discount_bp);
        if !(0..=10_000).contains(&disc) {
            return invalid("discount must be between 0 and 100 %");
        }
        let valid = valid_until.unwrap_or(cur.valid_until);
        let notes = notes.unwrap_or(cur.notes);
        if notes.chars().count() > 4000 {
            return invalid("notes: at most 4000 characters");
        }
        let tx = self.conn.savepoint()?;
        tx.execute(
            "UPDATE quotes SET discount_bp = ?1, valid_until = ?2, notes = ?3, version = version + 1, updated_by = ?4, updated_at = ?5 WHERE id = ?6",
            params![disc, iso(valid), notes, actor, now(), id],
        )?;
        record(
            &tx,
            actor,
            "quote.updated",
            "quote",
            Some(id),
            json!({ "discount_bp": disc, "valid_until": iso(valid) }),
        )?;
        tx.commit()?;
        self.quote_get(id, today)
    }

    /// Draft -> sent. Needs a line and a validity date not in the past.
    pub fn quote_send(
        &mut self,
        id: i64,
        today: NaiveDate,
        version: i64,
        actor: &str,
    ) -> Result<Quote> {
        let cur = self.fresh_quote(id, version, today)?;
        Self::draft_only(&cur)?;
        if cur.lines.is_empty() {
            return invalid("a quote needs at least one line before sending");
        }
        match cur.valid_until {
            None => return invalid("set a valid-until date before sending"),
            Some(v) if v < today => return invalid("the valid-until date is in the past"),
            Some(_) => {}
        }
        let tx = self.conn.savepoint()?;
        tx.execute(
            "UPDATE quotes SET status = 'sent', sent_on = ?1, version = version + 1, updated_by = ?2, updated_at = ?3 WHERE id = ?4",
            params![iso(Some(today)), actor, now(), id],
        )?;
        record(
            &tx,
            actor,
            "quote.sent",
            "quote",
            Some(id),
            json!({ "number": cur.number, "revision": cur.revision, "gross_cents": cur.totals.gross_cents }),
        )?;
        tx.commit()?;
        self.quote_get(id, today)
    }

    /// Sent -> accepted or rejected. An expired quote is refused.
    pub fn quote_decide(
        &mut self,
        id: i64,
        accepted: bool,
        today: NaiveDate,
        version: i64,
        actor: &str,
    ) -> Result<Quote> {
        let cur = self.fresh_quote(id, version, today)?;
        match cur.status {
            QuoteStatus::Sent => {}
            QuoteStatus::Expired => {
                return invalid(format!(
                    "quote {} expired on {}; revise it with a new date",
                    cur.number,
                    iso(cur.valid_until).unwrap_or_default()
                ))
            }
            other => {
                return invalid(format!(
                    "quote {} is {}; only sent quotes are accepted or rejected",
                    cur.number,
                    other.as_str()
                ))
            }
        }
        let status = if accepted { "accepted" } else { "rejected" };
        let tx = self.conn.savepoint()?;
        tx.execute(
            "UPDATE quotes SET status = ?1, decided_on = ?2, version = version + 1, updated_by = ?3, updated_at = ?4 WHERE id = ?5",
            params![status, iso(Some(today)), actor, now(), id],
        )?;
        record(
            &tx,
            actor,
            &format!("quote.{status}"),
            "quote",
            Some(id),
            json!({ "number": cur.number, "revision": cur.revision, "gross_cents": cur.totals.gross_cents }),
        )?;
        tx.commit()?;
        self.quote_get(id, today)
    }

    /// New draft revision of a sent, rejected or expired quote; the old one
    /// becomes superseded.
    pub fn quote_revise(&mut self, id: i64, today: NaiveDate, actor: &str) -> Result<Quote> {
        let cur = self.quote_get(id, today)?;
        if !matches!(
            cur.status,
            QuoteStatus::Sent | QuoteStatus::Rejected | QuoteStatus::Expired
        ) {
            return invalid(format!(
                "quote {} is {}; only sent, rejected or expired quotes are revised (drafts are edited)",
                cur.number,
                cur.status.as_str()
            ));
        }
        let t = now();
        let tx = self.conn.savepoint()?;
        tx.execute(
            "INSERT INTO quotes (deal_id, number, revision, status, valid_until, discount_bp, currency, notes, updated_by, created_at, updated_at)
             VALUES (?1, ?2, ?3, 'draft', ?4, ?5, ?6, ?7, ?8, ?9, ?9)",
            params![
                cur.deal_id,
                cur.number,
                cur.revision + 1,
                iso(cur.valid_until),
                cur.discount_bp,
                cur.currency,
                cur.notes,
                actor,
                t
            ],
        )?;
        let new_id = tx.last_insert_rowid();
        for l in &cur.lines {
            tx.execute(
                "INSERT INTO quote_lines (quote_id, position, description, qty_milli, unit_cents, vat_pct) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![new_id, l.position, l.description, l.qty_milli, l.unit_cents, l.vat_pct],
            )?;
        }
        tx.execute(
            "UPDATE quotes SET status = 'superseded', version = version + 1, updated_by = ?1, updated_at = ?2 WHERE id = ?3",
            params![actor, t, id],
        )?;
        record(
            &tx,
            actor,
            "quote.revised",
            "quote",
            Some(new_id),
            json!({ "number": cur.number, "revision": cur.revision + 1, "from": id }),
        )?;
        tx.commit()?;
        self.quote_get(new_id, today)
    }
}
