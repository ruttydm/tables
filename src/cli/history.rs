//! `tables snapshot`: keeps what a table's cards say now beside it, a row for each day, so that
//! a chart can show how they moved.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use serde_json::json;

use super::Done;
use super::args::Args;
use super::look::print_json;
use super::source::{From, Source, settings};
use super::text;
use crate::app::now_serial;
use crate::engine::schema::Money;
use crate::engine::{Cell, Format, Pos, Value, date, value};
use crate::files::Table;

/// Where the figures of a table are kept.
fn beside(path: &Path) -> PathBuf {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    path.with_file_name(format!("{stem}.history.csv"))
}

pub fn snapshot(a: &Args) -> Done {
    if a.words.is_empty() {
        return Err("Which file? For example: tables snapshot net-worth.csv".into());
    }
    let day = match a.get("date") {
        None | Some("today") => now_serial().floor(),
        Some(d) => date::parse(d)
            .map(f64::floor)
            .ok_or_else(|| format!("{d:?} isn’t a day. Write one like 2026-12-31."))?,
    };
    let mut replies = Vec::new();
    for name in &a.words {
        let s = Source::open(name)?;
        let From::File(table) = &s.from else {
            return Err("Only a file can have its history kept beside it.".into());
        };
        let to = beside(&table.path);
        let figures = figures(&s)?;
        let changed = keep(&to, day, &figures, a.has("dry-run"))?;
        let shown: Vec<String> = (figures.iter())
            .map(|(label, v, f)| format!("{label} {}", value::display(v, *f, None)))
            .collect();
        let verb = match (a.has("dry-run"), changed) {
            (true, _) => "Would note",
            (_, true) => "Noted",
            (_, false) => "Already has",
        };
        if a.has("json") {
            replies.push(json!({
                "file": to, "date": date::iso(day), "written": changed && !a.has("dry-run"),
                "figures": figures.iter().map(|(l, v, _)| (l.clone(), json!(v.number())))
                    .collect::<serde_json::Map<_, _>>(),
            }));
        } else {
            text::out(&format!("{}: {}\n", date::iso(day), shown.join(", ")));
            text::note(&format!("{verb} it in {}.", to.display()));
        }
    }
    if a.has("json") {
        print_json(&json!(replies));
    }
    Ok(0)
}

type Named = (String, Value, Format);

/// The cards that are numbers. An error among them would leave a hole that looks like a fact.
fn figures(s: &Source) -> Result<Vec<Named>, String> {
    let mut out = Vec::new();
    for (c, shown) in s.sheet.look.cards.iter().zip(&s.calc.top.cards) {
        if let Value::Err(e) = shown.value.value {
            return Err(format!(
                "The card {:?} shows {}, so nothing was noted. {}",
                c.label,
                e.text(),
                e.explain()
            ));
        }
        let format = if c.percent {
            Format::Percent
        } else {
            shown.value.format
        };
        if shown.value.value.number().is_some() {
            out.push((c.label.trim().into(), shown.value.value.clone(), format));
        }
    }
    if out.is_empty() {
        return Err(format!(
            "{} has no cards with numbers. Add one with `tables card`.",
            s.title()
        ));
    }
    Ok(out)
}

/// Writes a day's figures, over any from earlier the same day. Returns whether the file changed.
fn keep(path: &Path, day: f64, figures: &[Named], dry: bool) -> Result<bool, String> {
    let settings = settings(Some(path))?;
    let text = |s: String| Cell {
        input: s.into(),
        ..Cell::default()
    };
    let (table, mut sheet) = if path.exists() {
        Table::open(path)?
    } else if dry {
        return Ok(true);
    } else {
        let (table, mut sheet) = Table::create(path)?;
        sheet.file = Some((1, 1));
        sheet.put(Pos::new(0, 0), text("date".into()));
        (table, sheet)
    };
    let headings: Vec<String> = (0..sheet.data().0)
        .map(|c| sheet.input(Pos::new(c, 0)).trim().to_string())
        .collect();
    if !headings.first().is_some_and(|h| h == "date") {
        return Err(format!(
            "{} is in the way: its first column isn’t called date.",
            path.display()
        ));
    }
    let mut cols = headings.len() as u32;
    let places: Vec<u32> = (figures.iter())
        .map(|(label, v, format)| {
            if let Some(c) = headings.iter().position(|h| h == label) {
                return c as u32;
            }
            let c = cols;
            cols += 1;
            sheet.put(Pos::new(c, 0), text(label.clone()));
            let column = Rc::make_mut(&mut sheet.columns).entry(c).or_default();
            column.format = *format;
            column.chosen = true;
            if let Some(cur) = v.currency() {
                column.format = Format::Currency;
                column.money = Money::Is(cur);
            }
            c
        })
        .collect();
    let (iso, end) = (date::iso(day), sheet.data().1);
    sheet.file = Some((cols, end));
    let first = Pos::new(0, end);
    let at = |row: &u32| date::parse(sheet.input(Pos::new(0, *row))).map(f64::floor);
    let row = match (1..end).find(|r| at(r) == Some(day)) {
        Some(row) => row,
        None => {
            // In order of days, whichever was noted first.
            let before = (1..end).find(|r| at(r).is_some_and(|d| d > day));
            match before {
                Some(row) => {
                    sheet.splice(crate::engine::Splice {
                        cols: false,
                        at: row,
                        count: 1,
                    });
                    row
                }
                None => sheet.add_row(),
            }
        }
    };
    debug_assert!(row <= first.row);
    sheet.put(Pos::new(0, row), text(iso));
    for (c, (_, v, _)) in places.into_iter().zip(figures) {
        let n = value::round_half_up(v.number().unwrap_or_default(), 6);
        // Amounts to the cent, as money is.
        let n = if v.currency().is_some() {
            value::round_half_up(n, 2)
        } else {
            n
        };
        sheet.put(Pos::new(c, row), text(value::general(n, 15)));
    }
    let mut s = Source::file(table, sheet, settings);
    if dry { Ok(true) } else { s.save() }
}
