//! Quote documents: Typst source, and a PDF through the Typst CLI
//! (`DEALCRAFT_TYPST`, else `typst` on PATH). No PDF is ever faked: without
//! Typst the .typ source is still written and the error says how to get it.
//!
//! Every user-supplied text goes into the source as a Typst string literal
//! (`#"..."`), so markup characters in descriptions cannot change layout.

use craft_biz::Money;
use dealcraft_store::Quote;
use std::path::Path;
use std::process::Command;

/// Page setup shared by every quote. No packages, no network fonts.
pub const TEMPLATE_HEAD: &str = "#set page(paper: \"a4\", margin: (x: 2cm, y: 2.2cm))
#set text(size: 10pt, lang: \"de\")
#set table(stroke: 0.5pt + luma(150), inset: 5pt)
";

/// Who sends the quote to whom.
pub struct Parties<'a> {
    pub seller: &'a str,
    pub seller_address: Option<&'a str>,
    pub seller_vat_id: Option<&'a str>,
    pub customer: &'a str,
    pub deal_title: &'a str,
}

/// A Typst string literal for any text.
pub fn lit(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => {}
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

pub fn money(cents: i64) -> String {
    Money::from_cents(cents).format_de()
}

/// Thousandths as a DE decimal: 1500 -> "1,5", 2000 -> "2".
pub fn qty(milli: i64) -> String {
    decimal(milli, 3)
}

/// Basis points as a DE percent figure: 250 -> "2,5".
pub fn pct(bp: i64) -> String {
    decimal(bp, 2)
}

fn decimal(v: i64, places: u32) -> String {
    let div = 10_i64.pow(places);
    let whole = v / div;
    let frac = format!("{:0width$}", (v % div).abs(), width = places as usize);
    let frac = frac.trim_end_matches('0');
    if frac.is_empty() {
        whole.to_string()
    } else {
        format!("{whole},{frac}")
    }
}

fn day(d: chrono::NaiveDate) -> String {
    d.format("%d.%m.%Y").to_string()
}

/// The whole document.
pub fn to_typst(q: &Quote, p: &Parties<'_>, issued: chrono::NaiveDate) -> String {
    let mut s = String::from(TEMPLATE_HEAD);
    s.push_str("#align(right)[\n");
    s.push_str(&format!("#text(weight: \"bold\", {})\n", lit(p.seller)));
    for line in p
        .seller_address
        .unwrap_or("")
        .lines()
        .filter(|l| !l.trim().is_empty())
    {
        s.push_str(&format!("#linebreak()#{}\n", lit(line.trim())));
    }
    if let Some(v) = p.seller_vat_id.filter(|v| !v.trim().is_empty()) {
        s.push_str(&format!(
            "#linebreak()#{}\n",
            lit(&format!("UID: {}", v.trim()))
        ));
    }
    s.push_str("]\n#v(1.2cm)\n");
    s.push_str(&format!("#{}\n#v(0.8cm)\n", lit(p.customer)));
    s.push_str(&format!(
        "#text(size: 16pt, weight: \"bold\", {})\n#linebreak()\n",
        lit(&format!("Angebot {}", q.number))
    ));
    s.push_str(&format!(
        "#{}\n#linebreak()\n#{}\n#v(0.5cm)\n",
        lit(&format!("Revision {} - Datum {}", q.revision, day(issued))),
        lit(&format!("Betreff: {}", p.deal_title))
    ));
    s.push_str("#table(\n  columns: (auto, 1fr, auto, auto, auto, auto),\n  align: (right, left, right, right, right, right),\n  [*Pos*], [*Beschreibung*], [*Menge*], [*Einzelpreis*], [*USt*], [*Netto*],\n");
    for (i, l) in q.lines.iter().enumerate() {
        s.push_str(&format!(
            "  {}, {}, {}, {}, {}, {},\n",
            lit(&(i + 1).to_string()),
            lit(&l.description),
            lit(&qty(l.qty_milli)),
            lit(&money(l.unit_cents)),
            lit(&format!("{} %", l.vat_pct)),
            lit(&money(l.net_cents)),
        ));
    }
    s.push_str(")\n#v(0.4cm)\n#align(right)[#table(\n  columns: (auto, auto),\n  stroke: none,\n  align: (left, right),\n");
    let t = &q.totals;
    let mut row = |label: String, value: String| {
        s.push_str(&format!("  {}, {},\n", lit(&label), lit(&value)));
    };
    row("Summe netto".into(), money(t.net_cents));
    if q.discount_bp > 0 {
        row(
            format!("Rabatt {} %", pct(q.discount_bp)),
            format!("-{}", money(t.discount_cents)),
        );
    }
    for (rate, net, vat) in &t.by_rate {
        row(format!("USt {rate} % auf {}", money(*net)), money(*vat));
    }
    row(
        format!("Gesamt brutto ({})", q.currency),
        money(t.gross_cents),
    );
    s.push_str(")]\n#v(0.6cm)\n");
    if let Some(v) = q.valid_until {
        s.push_str(&format!(
            "#{}\n",
            lit(&format!("Dieses Angebot ist gültig bis {}.", day(v)))
        ));
    }
    if !q.notes.trim().is_empty() {
        s.push_str(&format!("#v(0.4cm)\n#{}\n", lit(q.notes.trim())));
    }
    s
}

/// `DEALCRAFT_TYPST` if set, else `typst` on PATH.
pub fn typst_bin() -> String {
    std::env::var("DEALCRAFT_TYPST")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "typst".into())
}

/// Run `typst compile src out`. A missing binary gives an install hint.
pub fn compile_pdf(src: &Path, out: &Path) -> Result<(), String> {
    let bin = typst_bin();
    let mut cmd = Command::new(&bin);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    match cmd.arg("compile").arg(src).arg(out).output() {
        Err(_) => Err(format!(
            "PDF needs the Typst CLI ({bin} not found). Install it (winget install --id Typst.Typst) or set DEALCRAFT_TYPST; the .typ source is written without it."
        )),
        Ok(o) if !o.status.success() => Err(format!(
            "typst failed: {}",
            String::from_utf8_lossy(&o.stderr).trim()
        )),
        Ok(_) if !out.exists() => Err("typst reported success but wrote no PDF".into()),
        Ok(_) => Ok(()),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn literal_escapes() {
        assert_eq!(lit("a\"b\\c\nd"), r#""a\"b\\c\nd""#);
    }

    #[test]
    fn decimals() {
        assert_eq!(qty(1500), "1,5");
        assert_eq!(qty(2000), "2");
        assert_eq!(qty(125), "0,125");
        assert_eq!(pct(250), "2,5");
        assert_eq!(pct(500), "5");
    }
}
