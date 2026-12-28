//! Commands that only read: `show`, `columns`, `sum` and `calc`.

use std::collections::BTreeMap;

use serde_json::{Map, Value as Json, json};

use super::Done;
use super::args::Args;
use super::source::Source;
use super::table_word;
use super::text::{self, Column, count};
use crate::edit::tidy;
use crate::engine::fx::Rate;
use crate::engine::schema::Money;
use crate::engine::value::{self, ErrorKind};
use crate::engine::{Cur, Format, On, Pos, Rect, Value, date, parse};

/// A value for JSON: numbers as numbers, dates as `2026-12-21`.
pub fn json_value(s: &Source, p: Pos) -> Json {
    let Some(c) = s.calc.values().get(&p) else {
        return Json::Null;
    };
    match &c.value {
        Value::Empty => Json::Null,
        Value::Bool(b) => json!(b),
        Value::Text(t) => json!(&**t),
        Value::Spark(_) => json!(s.calc.display(&s.sheet, p)),
        Value::Err(e) => json!(e.text()),
        Value::Num(_) if matches!(c.format, Format::Date | Format::DateTime) => {
            json!(s.calc.plain(p))
        }
        Value::Num(n) | Value::Money(n, _) => number(*n),
    }
}

/// Whole numbers without a `.0`, and no more digits than are true.
pub fn number(n: f64) -> Json {
    if n.fract() == 0.0 && n.abs() < 9e15 {
        return json!(n as i64);
    }
    value::general(n, 15)
        .parse::<f64>()
        .map_or(json!(n), |n| json!(n))
}

pub fn print_json(v: &Json) {
    text::out(&(serde_json::to_string_pretty(v).unwrap_or_default() + "\n"));
}

/// The cells a word like `B2:D9` names.
pub fn range(word: &str) -> Option<Rect> {
    let input = format!("={}", word.trim().to_uppercase());
    match parse::references(&input)[..] {
        [(r, ref span)] if *span == (1..input.len()) => Some(r.rect()),
        _ => None,
    }
}

/// Conversions made for a listing, to say which rates they took.
#[derive(Default)]
pub struct Used {
    /// By currency: how many amounts, the lowest and highest rate, and the days they are from.
    by: BTreeMap<Cur, (usize, f64, f64, i64, i64)>,
    /// The longest a rate was from before the day it stood in for.
    oldest: i64,
    /// Amounts without a rate, by currency.
    missing: BTreeMap<Cur, (usize, f64)>,
    /// Amounts whose row has no date.
    undated: usize,
}

impl Used {
    /// Converts one amount and remembers how. Nothing for a cell without an amount.
    pub fn convert(&mut self, s: &Source, p: Pos, to: Cur, on: On) -> Option<(f64, Rate)> {
        let cur = s.calc.value(p).currency()?;
        match s.calc.convert(p, to, on) {
            Ok((n, rate)) => {
                if cur != to {
                    let day = match on {
                        On::Day(d) => d,
                        On::Column(c) => s.calc.value(Pos::new(c, p.row)).number().unwrap_or(0.0),
                    };
                    self.oldest = self.oldest.max(day as i64 - rate.day);
                    let e = self
                        .by
                        .entry(cur)
                        .or_insert((0, f64::MAX, 0.0, i64::MAX, i64::MIN));
                    e.0 += 1;
                    e.1 = e.1.min(rate.rate);
                    e.2 = e.2.max(rate.rate);
                    e.3 = e.3.min(rate.day);
                    e.4 = e.4.max(rate.day);
                }
                Some((n, rate))
            }
            Err(Some((cur, day))) => {
                let e = self.missing.entry(cur).or_insert((0, day));
                e.0 += 1;
                None
            }
            Err(None) => {
                self.undated += 1;
                None
            }
        }
    }

    /// What a person needs to trust the numbers.
    pub fn notes(&self, s: &Source, to: Cur, on: On) -> Vec<String> {
        let mut out = Vec::new();
        let when = match on {
            On::Column(c) => format!("the last rate on or before each row’s {}", s.name(c)),
            On::Day(d) => format!("the last rate on or before {}", date::iso(d)),
        };
        if !self.by.is_empty() {
            out.push(format!("Converted to {to} with {when}:"));
        }
        for (cur, (n, low, high, first, last)) in &self.by {
            let rate = if low == high {
                value::general(*low, 6)
            } else {
                format!("{}–{}", value::general(*low, 6), value::general(*high, 6))
            };
            let days = if first == last {
                date::iso(*first as f64)
            } else {
                format!(
                    "{} to {}",
                    date::iso(*first as f64),
                    date::iso(*last as f64)
                )
            };
            out.push(format!(
                "  1 {cur} = {rate} {to}, {}, rates of {days}",
                count(*n, "amount")
            ));
        }
        if self.oldest > 7 {
            out.push(format!(
                "  Some rates are up to {} days older than their row.",
                self.oldest
            ));
        }
        for (cur, (n, day)) in &self.missing {
            out.push(format!(
                "Not converted: {} in {cur}, with no rate near {}. `tables fx` shows which there are.",
                count(*n, "amount"),
                date::iso(*day)
            ));
        }
        if self.undated > 0 {
            out.push(format!(
                "Not converted: {} in rows without a date.",
                count(self.undated, "amount")
            ));
        }
        out
    }

    pub fn json(&self) -> Json {
        json!({
            "rates": self.by.iter().map(|(cur, (n, low, high, first, last))| json!({
                "currency": cur.code(), "amounts": n, "lowest": number(*low), "highest": number(*high),
                "from": date::iso(*first as f64), "to": date::iso(*last as f64),
            })).collect::<Vec<_>>(),
            "missing": self.missing.iter().map(|(cur, (n, day))| json!({
                "currency": cur.code(), "amounts": n, "near": date::iso(*day),
            })).collect::<Vec<_>>(),
            "without_date": self.undated,
        })
    }
}

/// The columns asked for with `--cols`, or all of them.
pub fn chosen(s: &Source, a: &Args) -> Result<Vec<u32>, String> {
    let names = a.list("cols");
    if names.is_empty() {
        return Ok(s.columns());
    }
    names.iter().map(|n| s.column(n)).collect()
}

/// Puts rows in order by a column, like the app does: blanks last.
pub fn order(s: &Source, rows: &mut [u32], by: &str) -> Result<(), String> {
    let (name, down) = match by.strip_prefix('-') {
        Some(n) if s.column(by).is_err() => (n, true),
        _ => (by, false),
    };
    let col = s.column(name)?;
    let value = |r: &u32| s.calc.value(Pos::new(col, *r));
    rows.sort_by(|a, b| {
        let (a, b) = (value(a), value(b));
        match (&a, &b) {
            (Value::Empty, Value::Empty) => std::cmp::Ordering::Equal,
            (Value::Empty, _) => std::cmp::Ordering::Greater,
            (_, Value::Empty) => std::cmp::Ordering::Less,
            _ if down => b.compare(&a),
            _ => a.compare(&b),
        }
    });
    Ok(())
}

pub fn show(a: &Args) -> Done {
    let s = Source::open(table_word(a)?)?;
    let mut cols = chosen(&s, a)?;
    let mut rows = s.filtered(a)?;
    let extent = s.calc.extent(&s.sheet).1;
    let end = s.data_rows().end;
    // Totals under the table belong to all of it, not to a part.
    let mut below: Vec<u32> = if a.has("where") || a.has("sort") {
        Vec::new()
    } else {
        (end..extent).collect()
    };
    if let Some(word) = a.words.get(1) {
        let r = range(word).ok_or_else(|| {
            format!("{word:?} isn’t a range. Write one like B2:D9, or pick columns with --cols.")
        })?;
        cols.retain(|c| (r.min.col..=r.max.col).contains(c));
        let inside = |row: &u32| (r.min.row..=r.max.row).contains(row);
        rows.retain(inside);
        below.retain(inside);
    }
    if let Some(by) = a.get("sort") {
        order(&s, &mut rows, by)?;
    }
    let all = rows.len();
    let limit = match a.number("limit")? {
        Some(0) => usize::MAX,
        Some(n) => n,
        None if a.has("json") || a.has("csv") || a.has("md") => usize::MAX,
        None => 40,
    };
    if a.has("tail") && all > limit {
        rows.drain(..all - limit);
    } else {
        rows.truncate(limit);
    }

    let to = s.target(a)?;
    let on = match to {
        Some(_) => Some(s.on(a)?),
        None => None,
    };
    let mut used = Used::default();
    // The columns with amounts to convert, each followed by what it comes to.
    let converted: Vec<u32> = match to {
        Some(to) => cols
            .iter()
            .copied()
            .filter(|c| {
                rows.iter().any(
                    |r| matches!(s.calc.value(Pos::new(*c, *r)), Value::Money(_, cur) if cur != to),
                )
            })
            .collect(),
        None => Vec::new(),
    };
    if let Some(to) = to.filter(|_| converted.is_empty()) {
        text::note(&format!("There are no amounts to convert to {to}."));
    }
    let cell = |p: Pos| {
        let input = s.sheet.input(p);
        if a.has("formulas") && s.sheet.cell(p).is_some_and(|c| c.is_formula()) {
            input.to_string()
        } else if a.has("raw") || a.has("csv") {
            s.calc.plain(p)
        } else {
            s.calc.display(&s.sheet, p)
        }
    };

    if a.has("json") {
        let mut out = Vec::new();
        for r in rows.iter().chain(&below) {
            let mut row = Map::new();
            row.insert("row".into(), json!(r + 1));
            for c in &cols {
                let p = Pos::new(*c, *r);
                let name = s.name(*c);
                let v = if a.has("formulas") && s.sheet.cell(p).is_some_and(|c| c.is_formula()) {
                    json!(s.sheet.input(p))
                } else {
                    json_value(&s, p)
                };
                row.insert(name.clone(), v);
                if let (Some(to), Some(on), true) = (to, on, converted.contains(c) && *r < end)
                    && let Some((n, rate)) = used.convert(&s, p, to, on)
                {
                    row.insert(
                        format!("{name} in {to}"),
                        json!({"amount": number(n), "rate": number(rate.rate), "rate_date": date::iso(rate.day as f64)}),
                    );
                }
            }
            out.push(Json::Object(row));
        }
        let mut reply = json!({
            "table": s.title(),
            "columns": cols.iter().map(|c| describe(&s, *c)).collect::<Vec<_>>(),
            "matched": all,
            "rows": out,
        });
        if to.is_some() {
            reply["converted"] = used.json();
        }
        print_json(&reply);
        return Ok(0);
    }

    let mut columns = vec![Column {
        name: "row".into(),
        right: true,
    }];
    for c in &cols {
        let number = matches!(
            s.sheet.columns.get(c).map(|c| c.format),
            Some(Format::Number | Format::Currency | Format::Percent)
        ) || rows
            .iter()
            .map(|r| s.calc.value(Pos::new(*c, *r)))
            .find(|v| *v != Value::Empty)
            .is_some_and(|v| v.number().is_some());
        let name = s.name(*c);
        if converted.contains(c) {
            let name = format!("{name} in {}", to.expect("there is something to convert"));
            columns.push(Column {
                name: s.name(*c),
                right: number,
            });
            columns.push(Column { name, right: true });
        } else {
            columns.push(Column {
                name,
                right: number,
            });
        }
    }
    let mut lines = Vec::new();
    for r in rows.iter().chain(&below) {
        let mut line = vec![(r + 1).to_string()];
        for c in &cols {
            let p = Pos::new(*c, *r);
            line.push(cell(p));
            if converted.contains(c) {
                let (to, on) = (to.expect("checked"), on.expect("checked"));
                let n = (*r < end).then(|| used.convert(&s, p, to, on)).flatten();
                line.push(match n {
                    Some((n, _)) if a.has("raw") || a.has("csv") => value::general(n, 15),
                    Some((n, _)) => value::display(&Value::Money(n, to), Format::Currency, None),
                    None => String::new(),
                });
            }
        }
        lines.push(line);
    }
    if a.has("csv") {
        let names = columns[1..].iter().map(|c| c.name.clone()).collect();
        let rows = std::iter::once(names).chain(lines.into_iter().map(|mut l| {
            l.remove(0);
            l
        }));
        text::out(&(crate::engine::delimited::write(rows, ',') + "\n"));
    } else if a.has("md") {
        columns.remove(0);
        for l in &mut lines {
            l.remove(0);
        }
        text::out(&text::markdown(&columns, &lines));
    } else {
        let most = if a.has("wide") { usize::MAX } else { 40 };
        text::out(&text::grid(&columns, &lines, most));
        let shown = rows.len();
        let what = if a.has("where") {
            "matching row"
        } else {
            "row"
        };
        text::out(&text::dim(&if shown < all {
            format!("{shown} of {}. --limit 0 shows all.\n", count(all, what))
        } else {
            format!("{}\n", count(all, what))
        }));
    }
    if let (Some(to), Some(on)) = (to, on) {
        for n in used.notes(&s, to, on) {
            text::note(&n);
        }
    }
    Ok(0)
}

/// A column in a few words, for `columns` and JSON.
fn describe(s: &Source, col: u32) -> Json {
    let c = s.sheet.columns.get(&col).copied().unwrap_or_default();
    let values: Vec<Value> = s
        .data_rows()
        .map(|r| s.calc.value(Pos::new(col, r)))
        .filter(|v| *v != Value::Empty)
        .collect();
    let formula = s.data_rows().next().and_then(|r| {
        let cell = s.sheet.cell(Pos::new(col, r))?;
        cell.is_formula().then(|| cell.input.to_string())
    });
    let mut found: Vec<Cur> = values.iter().filter_map(Value::currency).collect();
    found.sort();
    found.dedup();
    let kind = match c.format {
        Format::Date => "date",
        Format::DateTime => "datetime",
        Format::Percent => "percent",
        _ if !found.is_empty() => "currency",
        _ if !values.is_empty()
            && values.iter().filter(|v| v.number().is_some()).count() * 2 > values.len() =>
        {
            "number"
        }
        _ if values.is_empty() => "empty",
        _ => "text",
    };
    let mut out = json!({
        "name": s.name(col),
        "column": crate::engine::col_name(col),
        "type": kind,
        "filled": values.len(),
    });
    if !found.is_empty() {
        out["currencies"] = json!(found.iter().map(Cur::code).collect::<Vec<_>>());
    }
    if let Money::From(from) = c.money {
        out["currency_from"] = json!(s.name(from));
    }
    if let Some(f) = formula {
        out["formula"] = json!(f);
    }
    if c.hidden {
        out["hidden"] = json!(true);
    }
    if let Some(f) = s.sheet.filters.get(&col) {
        out["filter"] = json!(f.to_string());
    }
    let example = s
        .data_rows()
        .map(|r| s.calc.display(&s.sheet, Pos::new(col, r)))
        .find(|d| !d.is_empty());
    out["example"] = json!(example);
    out
}

pub fn columns(a: &Args) -> Done {
    let s = Source::open(table_word(a)?)?;
    let all: Vec<Json> = s.columns().iter().map(|c| describe(&s, *c)).collect();
    if a.has("json") {
        print_json(&json!({"table": s.title(), "rows": s.data_rows().len(), "columns": all}));
        return Ok(0);
    }
    let names = ["", "name", "type", "currency", "filled", "example", "note"];
    let columns: Vec<Column> = names
        .iter()
        .map(|n| Column {
            name: n.to_string(),
            right: *n == "filled",
        })
        .collect();
    let rows: Vec<Vec<String>> = all
        .iter()
        .map(|c| {
            let get = |k: &str| c[k].as_str().unwrap_or_default().to_string();
            let found: Vec<&str> = c["currencies"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Json::as_str)
                .collect();
            let mut money = if found.len() > 6 {
                format!("{} and {} more", found[..5].join(" "), found.len() - 5)
            } else {
                found.join(" ")
            };
            if let Some(from) = c["currency_from"].as_str() {
                money += &format!(", from {from}");
            }
            let mut note = Vec::new();
            if let Some(f) = c["formula"].as_str() {
                note.push(f.to_string());
            }
            if c["hidden"] == true {
                note.push("hidden".into());
            }
            if let Some(f) = c["filter"].as_str() {
                note.push(format!("filter {f}"));
            }
            vec![
                get("column"),
                get("name"),
                get("type"),
                money,
                c["filled"].to_string(),
                get("example"),
                note.join(", "),
            ]
        })
        .collect();
    text::out(&text::grid(&columns, &rows, 48));
    text::out(&text::dim(&format!(
        "{}\n",
        count(s.data_rows().len(), "row")
    )));
    Ok(0)
}

#[derive(Default)]
struct Total {
    n: usize,
    sum: f64,
    /// In the currency asked for, while every amount had a rate.
    converted: Option<f64>,
}

pub fn sum(a: &Args) -> Done {
    let s = Source::open(table_word(a)?)?;
    if a.words.len() < 2 {
        return Err("Which column? For example: tables sum payments.csv amount".into());
    }
    let cols = a.words[1..]
        .iter()
        .flat_map(|w| {
            if s.column(w).is_ok() {
                vec![w.as_str()]
            } else {
                w.split(',').collect()
            }
        })
        .map(|w| s.column(w))
        .collect::<Result<Vec<_>, _>>()?;
    let by = a
        .list("by")
        .iter()
        .map(|n| s.column(n))
        .collect::<Result<Vec<_>, _>>()?;
    let rows = s.filtered(a)?;
    let to = s.target(a)?;
    let on = match to {
        Some(_) => Some(s.on(a)?),
        None => None,
    };
    let mut used = Used::default();
    let mut groups: BTreeMap<(usize, Vec<String>, Option<Cur>), Total> = BTreeMap::new();
    let mut whole: Vec<Option<f64>> = vec![Some(0.0); cols.len()];
    let (mut skipped, mut words) = (0, 0);
    for (i, col) in cols.iter().enumerate() {
        for r in &rows {
            let p = Pos::new(*col, *r);
            let v = s.calc.value(p);
            let Some(n) = v.number() else {
                match v {
                    Value::Err(_) => skipped += 1,
                    Value::Text(_) => words += 1,
                    _ => {}
                }
                continue;
            };
            let key: Vec<String> = by
                .iter()
                .map(|c| s.calc.display(&s.sheet, Pos::new(*c, *r)))
                .collect();
            let t = groups
                .entry((i, key, v.currency()))
                .or_insert_with(|| Total {
                    converted: Some(0.0),
                    ..Total::default()
                });
            t.n += 1;
            t.sum += n;
            if let (Some(to), Some(on)) = (to, on) {
                let n = used.convert(&s, p, to, on).map(|(n, _)| n);
                t.converted = t.converted.zip(n).map(|(a, b)| a + b);
                whole[i] = whole[i].zip(n).map(|(a, b)| a + b);
            }
        }
    }
    let money = |n: f64, cur: Option<Cur>| match cur {
        Some(_) => value::display(&Value::amount(n, cur), Format::Currency, None),
        None => value::display(
            &Value::Num(value::general(n, 15).parse().unwrap_or(n)),
            Format::Number,
            None,
        ),
    };
    if a.has("json") {
        let totals: Vec<Json> = groups
            .iter()
            .map(|((i, key, cur), t)| {
                let mut o = json!({"column": s.name(cols[*i])});
                for (c, k) in by.iter().zip(key) {
                    o[s.name(*c)] = json!(k);
                }
                o["currency"] = json!(cur.map(|c| c.code().to_string()));
                o["count"] = json!(t.n);
                o["sum"] = number(t.sum);
                if let Some(to) = to {
                    o[format!("sum in {to}")] = json!(t.converted.map(number));
                }
                o
            })
            .collect();
        let mut out = json!({"table": s.title(), "rows": rows.len(), "totals": totals});
        if let Some(to) = to {
            out["currency"] = json!(to.code());
            out["total"] = json!(
                cols.iter()
                    .zip(&whole)
                    .map(|(c, t)| (s.name(*c), json!(t.map(number))))
                    .collect::<Map<_, _>>()
            );
            out["converted"] = used.json();
        }
        out["errors"] = json!(skipped);
        out["text"] = json!(words);
        print_json(&out);
        return Ok(0);
    }

    let mut columns = Vec::new();
    let head = |name: &str, right: bool| Column {
        name: name.into(),
        right,
    };
    if cols.len() > 1 {
        columns.push(head("column", false));
    }
    columns.extend(by.iter().map(|c| head(&s.name(*c), false)));
    columns.push(head("count", true));
    columns.push(head("sum", true));
    if let Some(to) = to {
        columns.push(head(&format!("in {to}"), true));
    }
    let mut lines: Vec<Vec<String>> = groups
        .iter()
        .map(|((i, key, cur), t)| {
            let mut l = Vec::new();
            if cols.len() > 1 {
                l.push(s.name(cols[*i]));
            }
            l.extend(key.iter().cloned());
            l.push(t.n.to_string());
            l.push(money(t.sum, *cur));
            if to.is_some() {
                l.push(t.converted.map_or("no rate".into(), |n| money(n, to)));
            }
            l
        })
        .collect();
    if to.is_some() && groups.len() > cols.len() {
        for (i, c) in cols.iter().enumerate() {
            let mut l = vec![String::new(); columns.len()];
            l[0] = if cols.len() > 1 {
                format!("{} total", s.name(*c))
            } else {
                "Total".into()
            };
            let last = columns.len() - 1;
            l[last] = whole[i].map_or("incomplete".into(), |n| money(n, to));
            if by.is_empty() && cols.len() == 1 {
                // Nothing to put the word under but the count.
                l[0] = groups.values().map(|t| t.n).sum::<usize>().to_string();
            }
            lines.push(l);
        }
    }
    if lines.is_empty() {
        text::note("There are no numbers to total in those rows.");
        return Ok(0);
    }
    text::out(&text::grid(&columns, &lines, 48));
    if let (Some(to), Some(on)) = (to, on) {
        for n in used.notes(&s, to, on) {
            text::note(&n);
        }
    }
    if skipped > 0 {
        text::note(&format!(
            "Left out: {} with an error.",
            count(skipped, "cell")
        ));
    }
    if words > 0 {
        text::note(&format!(
            "Left out: {} with text instead of a number.",
            count(words, "cell")
        ));
    }
    Ok(0)
}

pub fn calc(a: &Args) -> Done {
    let first = a
        .words
        .first()
        .ok_or("Which formula? For example: tables calc prices.csv '=SUM(price)'")?;
    let (mut s, formulas) = if first.starts_with('=')
        || (a.words.len() == 1
            && !crate::files::is_table(first.as_ref())
            && !first.starts_with('@'))
    {
        let settings = super::source::settings(None)?;
        let sheet = crate::engine::Sheet::default();
        let mut s = Source::app(sheet, settings);
        s.run();
        (s, &a.words[..])
    } else {
        (Source::open(first)?, &a.words[1..])
    };
    if formulas.is_empty() {
        return Err("Which formula? For example: tables calc prices.csv '=SUM(price)'".into());
    }
    s.share(formulas);
    let mut status = 0;
    let mut replies = Vec::new();
    // Past everything, so results have room and no column reads them.
    let at = Pos::new(s.calc.extent(&s.sheet).0 + 1, 0);
    let before = s.sheet.clone();
    for f in formulas {
        let f = if f.starts_with('=') {
            f.clone()
        } else {
            format!("={f}")
        };
        s.sheet = before.clone();
        // Not `enter`, which would take a first row for a heading.
        let cell = crate::engine::Cell {
            input: tidy(&f).into(),
            ..Default::default()
        };
        s.sheet.put(at, cell);
        s.run();
        let block = s.calc.spill(at).unwrap_or(Rect::cell(at));
        let error = |v: &Value| match v {
            Value::Err(e) => Some(*e),
            _ => None,
        };
        let failed: Option<ErrorKind> = block.iter().find_map(|p| error(&s.calc.value(p)));
        if failed.is_some() {
            status = 1;
        }
        if a.has("json") {
            let mut o = json!({"formula": s.sheet.input(at)});
            if block.is_single() {
                o["value"] = json_value(&s, at);
                if let Some(c) = s.calc.value(at).currency() {
                    o["currency"] = json!(c.code());
                }
            } else {
                o["values"] = (block.min.row..=block.max.row)
                    .map(|r| {
                        (block.min.col..=block.max.col)
                            .map(|c| json_value(&s, Pos::new(c, r)))
                            .collect::<Json>()
                    })
                    .collect();
            }
            if let Some(e) = failed {
                o["error"] = json!(e.explain());
            }
            replies.push(o);
            continue;
        }
        if block.is_single() {
            text::out(&(s.calc.display(&s.sheet, at) + "\n"));
        } else {
            let rows: Vec<Vec<String>> = (block.min.row..=block.max.row)
                .map(|r| {
                    (block.min.col..=block.max.col)
                        .map(|c| s.calc.display(&s.sheet, Pos::new(c, r)))
                        .collect()
                })
                .collect();
            text::out(&(crate::engine::delimited::write(rows, '\t') + "\n"));
        }
        if let Some(e) = failed {
            text::note(&format!("{}: {}", tidy(&f), e.explain()));
        }
    }
    if a.has("json") {
        print_json(&if replies.len() == 1 {
            replies.remove(0)
        } else {
            json!(replies)
        });
    }
    Ok(status)
}
