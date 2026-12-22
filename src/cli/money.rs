//! `tables fx`: exchange rates.

use std::process::Command;

use serde_json::json;

use super::Done;
use super::args::Args;
use super::look::{number, print_json};
use super::source::{currency, settings};
use super::text::{self, Column, count};
use crate::app::now_serial;
use crate::engine::fx::Rates;
use crate::engine::{Format, Value, date, value};
use crate::files::project::{self, Settings};

/// Every day since 1999, for about 40 currencies.
const HISTORY: &str = "https://www.ecb.europa.eu/stats/eurofxref/eurofxref-hist.xml";

pub fn fx(a: &Args) -> Done {
    let here = std::path::Path::new("./x");
    let s = settings(Some(here))?;
    match a.words.first().map(String::as_str) {
        None => list(a, &s),
        Some("update") => update(),
        Some(_) => convert(a, &s),
    }
}

fn list(a: &Args, s: &Settings) -> Done {
    let (rates, wrong) = project::load_rates(&s.rates);
    let rows: Vec<_> = rates.currencies().collect();
    if a.has("json") {
        print_json(&json!({
            "files": s.rates,
            "currencies": rows.iter().map(|(c, n, first, last)| json!({
                "currency": c.code(), "days": n,
                "from": date::iso(*first as f64), "to": date::iso(*last as f64),
            })).collect::<Vec<_>>(),
            "problems": wrong,
        }));
        return Ok(0);
    }
    if rows.is_empty() {
        text::note(
            "There are no exchange rates yet. `tables fx update` downloads the European Central \
             Bank’s, or name your own file in .tables.toml: rates = \"rates.csv\".",
        );
    } else {
        let today = now_serial().floor() as i64;
        let head = |name: &str, right| Column {
            name: name.into(),
            right,
        };
        let columns = [
            head("currency", false),
            head("1 EUR is", true),
            head("latest", false),
            head("since", false),
            head("days", true),
        ];
        let lines: Vec<Vec<String>> = rows
            .iter()
            .map(|(c, n, first, last)| {
                let rate = rates.find(crate::engine::Cur::EUR, *c, *last as f64);
                let old = today - last;
                vec![
                    c.to_string(),
                    rate.map_or(String::new(), |r| value::general(r.rate, 7)),
                    format!(
                        "{}{}",
                        date::iso(*last as f64),
                        if old > 7 {
                            format!(" ({} ago)", count(old as usize, "day"))
                        } else {
                            String::new()
                        }
                    ),
                    date::iso(*first as f64),
                    n.to_string(),
                ]
            })
            .collect();
        text::out(&text::grid(&columns, &lines, 40));
    }
    for f in &s.rates {
        text::note(&format!("From {}", f.display()));
    }
    for w in wrong {
        text::note(&w);
    }
    Ok(0)
}

fn convert(a: &Args, s: &Settings) -> Done {
    let usage = "Write it as: tables fx 250 USD EUR 2026-03-31";
    let mut words = a.words.iter().map(String::as_str);
    let mut next = words.next().ok_or(usage)?;
    let amount = value::parse_number(next);
    if amount.is_some() {
        next = words.next().ok_or(usage)?;
    }
    let (from, to) = (currency(next)?, currency(words.next().ok_or(usage)?)?);
    let day = match words.next() {
        None | Some("today") => now_serial().floor(),
        Some(d) => {
            date::parse(d).ok_or_else(|| format!("{d:?} isn’t a day. Write it like 2026-03-31."))?
        }
    };
    let (rates, _) = project::load_rates(&s.rates);
    let rate = rates.find(from, to, day).ok_or_else(|| {
        format!(
            "There is no rate from {from} to {to} near {}. `tables fx` shows which there are.",
            date::iso(day)
        )
    })?;
    if a.has("json") {
        print_json(&json!({
            "from": from.code(), "to": to.code(), "rate": number(rate.rate),
            "rate_date": date::iso(rate.day as f64),
            "amount": amount.map(number),
            "converted": amount.map(|n| number(n * rate.rate)),
        }));
        return Ok(0);
    }
    if let Some(n) = amount {
        let shown = value::display(&Value::Money(n * rate.rate, to), Format::Currency, None);
        text::out(&(shown + "\n"));
    } else {
        text::out(&(value::general(rate.rate, 7) + "\n"));
    }
    text::note(&format!(
        "1 {from} = {} {to}, the rate of {}",
        value::general(rate.rate, 7),
        date::iso(rate.day as f64)
    ));
    Ok(0)
}

/// Downloads the central bank's history. Only ever when asked: Tables makes no other requests.
fn update() -> Done {
    let to = project::downloaded().ok_or("There is no home folder to keep rates in.")?;
    text::note(&format!("Downloading {HISTORY}"));
    let out = Command::new("curl")
        .args([
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            "--max-time",
            "120",
            HISTORY,
        ])
        .output()
        .map_err(|e| format!("Can’t run curl: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "The download failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    let rates = Rates::from_ecb(&String::from_utf8_lossy(&out.stdout));
    let n = rates.currencies().count();
    let Some(last) = rates.currencies().map(|(.., last)| last).max() else {
        return Err("The European Central Bank sent something other than rates.".into());
    };
    crate::files::replace(&to, rates.csv().as_bytes())
        .map_err(|e| format!("Can’t save {}: {e}", to.display()))?;
    text::note(&format!(
        "Saved rates for {n} currencies up to {} in {}.",
        date::iso(last as f64),
        to.display()
    ));
    Ok(0)
}
