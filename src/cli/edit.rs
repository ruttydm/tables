//! Commands that change a table: `set`, `add`, `delete`, `sort`, `column` and `new`.

use std::io::Read;
use std::path::Path;

use serde_json::{Value as Json, json};

use super::Done;
use super::args::Args;
use super::dress::{cells, tint};
use super::look::{print_json, range};
use super::source::{Source, currency};
use super::table_word;
use super::text::{self, count};
use crate::edit::tidy;
use crate::engine::filter::Filter;
use crate::engine::look::Show;
use crate::engine::schema::Money;
use crate::engine::{Cell, Cur, Format, Pos, Sheet, Splice, Value};
use crate::files::view::{Kind, land};
use crate::files::{Table, csv::Csv};

/// The most changes listed one by one.
const LIST: usize = 30;

/// Splits `price=4.85`, or `B7==SUM(B2:B6)`.
fn assignment(word: &str) -> Result<(&str, &str), String> {
    word.split_once('=')
        .map(|(name, value)| (name.trim(), value))
        .filter(|(name, _)| !name.is_empty())
        .ok_or_else(|| format!("{word:?} isn’t a change. Write one like price=4.85 or B7=4.85."))
}

/// What a person would call a row: its first text.
fn label(s: &Source, row: u32) -> String {
    let found = s
        .columns()
        .into_iter()
        .map(|c| s.calc.value(Pos::new(c, row)))
        .find_map(|v| match v {
            Value::Text(t) if !t.trim().is_empty() && Cur::known(&t).is_none() => Some(t),
            _ => None,
        });
    found.map_or(String::new(), |t| {
        let t: String = t.chars().take(32).collect();
        format!(" ({})", t.trim())
    })
}

/// Saves unless this is a rehearsal, and says what happened.
pub fn finish(s: &mut Source, a: &Args, changes: &[Json], lines: &[String], what: &str) -> Done {
    // "Add 1 row at the end" is said as "Added" once it has happened.
    let (verb, what) = what.split_once(' ').unwrap_or((what, ""));
    let dry = a.has("dry-run");
    let mut errors = Vec::new();
    for (p, c) in s.calc.values() {
        if let Value::Err(e) = c.value {
            errors.push((p.to_string(), e));
        }
    }
    let changed = !changes.is_empty() && (dry || s.save()?);
    if a.has("json") {
        print_json(&json!({
            "table": s.title(),
            "written": changed && !dry,
            "changes": changes,
            "errors": errors.iter().map(|(p, e)| json!({"cell": p, "error": e.text(), "why": e.explain()})).collect::<Vec<_>>(),
        }));
        return Ok(0);
    }
    for l in lines.iter().take(LIST) {
        text::out(&format!("{l}\n"));
    }
    if lines.len() > LIST {
        text::out(&format!("… and {} more\n", lines.len() - LIST));
    }
    text::note(&if changes.is_empty() {
        "Nothing to change.".into()
    } else if dry {
        format!("Would {} {what}. Nothing was written.", verb.to_lowercase())
    } else {
        format!(
            "{verb}{} {what}.",
            if verb.ends_with('e') { "d" } else { "ed" }
        )
    });
    for (p, e) in errors.iter().take(5) {
        text::note(&format!("{p} shows {}: {}", e.text(), e.explain()));
    }
    Ok(0)
}

/// Refuses a change that reaches more rows than one unless that was said to be meant.
fn guard(s: &Source, a: &Args, rows: &[u32]) -> Result<(), String> {
    if rows.is_empty() {
        return Err("No row passes --where.".into());
    }
    if rows.len() > 1 && !a.has("all") {
        let mut listed: Vec<String> = rows
            .iter()
            .take(8)
            .map(|r| format!("  row {}{}", r + 1, label(s, *r)))
            .collect();
        if rows.len() > 8 {
            listed.push(format!("  … and {} more", rows.len() - 8));
        }
        return Err(format!(
            "{} pass --where. Add --all to change every one, or narrow it down:\n{}",
            count(rows.len(), "row"),
            listed.join("\n")
        ));
    }
    Ok(())
}

/// Enters a value as an agent or script writes it: `1234.56`, `2026-12-21`, `=SUM(price)`.
fn enter(sheet: &mut Sheet, p: Pos, value: &str) {
    let input = land(&tidy(value), sheet.data().1);
    sheet.enter(p, &input);
}

/// A value for a column that has a list to pick from, written as the list has it. One that isn't
/// in the list is refused.
fn chosen(s: &Source, p: Pos, value: &str) -> Result<String, String> {
    let all = s.sheet.look.choices(p.col);
    let open = all.is_empty()
        || value.trim().is_empty()
        || value.starts_with('=')
        || p.row < u32::from(s.sheet.header);
    if open {
        return Ok(value.into());
    }
    let same = |c: &&String| c.eq_ignore_ascii_case(value.trim());
    all.iter().find(same).cloned().ok_or_else(|| {
        format!(
            "{value:?} isn’t one of the choices for {}: {}. `tables column FILE {} --choices` changes them.",
            s.name(p.col),
            all.join(", "),
            s.name(p.col)
        )
    })
}

/// Every cell that differs, results included.
fn compare(before: &Source, s: &Source) -> (Vec<Json>, Vec<String>) {
    let mut at: Vec<Pos> = before
        .sheet
        .cells()
        .keys()
        .chain(s.sheet.cells().keys())
        .copied()
        .collect();
    at.sort_by_key(|p| (p.row, p.col));
    at.dedup();
    let (mut json, mut lines) = (Vec::new(), Vec::new());
    for p in at {
        let (old, new) = (before.sheet.input(p), s.sheet.input(p));
        let (was, is) = (before.calc.plain(p), s.calc.plain(p));
        if old == new && was == is {
            continue;
        }
        // A result reads as the table shows it; its formula is only news when it changed.
        let show = |from: &Source, input: &str| match input.starts_with('=') {
            true if old == new => from.calc.display(&from.sheet, p),
            true => format!("{} ({input})", from.calc.display(&from.sheet, p)),
            false if input.is_empty() => "empty".into(),
            false => input.to_string(),
        };
        json.push(json!({"cell": p.to_string(), "column": s.name(p.col), "row": p.row + 1, "from": was, "to": is,
            "formula": new.starts_with('=').then_some(new)}));
        lines.push(format!(
            "{p} {}{}: {} → {}",
            s.name(p.col),
            label(s, p.row),
            show(before, old),
            show(s, new)
        ));
    }
    (json, lines)
}

pub fn set(a: &Args) -> Done {
    let name = table_word(a)?;
    let before = Source::open(name)?;
    let mut s = Source::open(name)?;
    if a.words.len() < 2 {
        return Err("What should change? For example: price=4.85 --where name=Alpha".into());
    }
    let changes = a.words[1..]
        .iter()
        .map(|w| assignment(w))
        .collect::<Result<Vec<_>, _>>()?;
    let mut places = Vec::new();
    if a.has("where") {
        let rows = s.filtered(a)?;
        guard(&s, a, &rows)?;
        for (name, value) in &changes {
            let col = s.column(name)?;
            places.extend(rows.iter().map(|r| (Pos::new(col, *r), *value)));
        }
    } else {
        for (name, value) in &changes {
            let Some(r) = range(name).or_else(|| cells(&s, name)) else {
                s.column(name)?;
                return Err(format!(
                    "Which row’s {name}? Add --where, or name the cell, such as C7."
                ));
            };
            if !r.is_single() && !a.has("all") {
                return Err(format!(
                    "{r} is several cells. Add --all to put the same in every one."
                ));
            }
            places.extend(r.iter().map(|p| (p, *value)));
        }
    }
    for (p, value) in places {
        // Totals and notes under the data are nobody's to choose.
        let value = if p.row < s.sheet.data().1 {
            chosen(&s, p, value)?
        } else {
            value.into()
        };
        enter(&mut s.sheet, p, &value);
    }
    s.run();
    let (json, lines) = compare(&before, &s);
    let what = format!("Change {}", count(json.len(), "cell"));
    finish(&mut s, a, &json, &lines, &what)
}

pub fn add(a: &Args) -> Done {
    let mut s = Source::open(table_word(a)?)?;
    let mut rows: Vec<Vec<(u32, String)>> = Vec::new();
    if let Some(from) = a.get("from") {
        let bytes = if from == "-" {
            let mut b = Vec::new();
            std::io::stdin()
                .read_to_end(&mut b)
                .map_err(|e| e.to_string())?;
            b
        } else {
            std::fs::read(from).map_err(|e| format!("Can’t read {from}: {e}"))?
        };
        let csv = Csv::read(&bytes, None)?;
        if csv.rows() == 0 {
            return Err("There are no rows to add.".into());
        }
        let cols = csv
            .row(0)
            .iter()
            .map(|h| s.column(h))
            .collect::<Result<Vec<_>, _>>()?;
        for i in 1..csv.rows() {
            rows.push(cols.iter().copied().zip(csv.row(i)).collect());
        }
    }
    if a.words.len() > 1 {
        let row = a.words[1..]
            .iter()
            .map(|w| {
                let (name, value) = assignment(w)?;
                Ok((s.column(name)?, value.to_string()))
            })
            .collect::<Result<Vec<_>, String>>()?;
        rows.push(row);
    }
    if rows.is_empty() {
        return Err("What should the row hold? For example: name=Delta price=12.5".into());
    }
    let (mut json, mut lines) = (Vec::new(), Vec::new());
    for mut row in rows {
        let at = s.sheet.add_row();
        // An amount may name its currency, which the currency column then takes. One given for
        // that column itself comes last and has the final say.
        row.sort_by_key(|(c, _)| is_currency_column(&s.sheet, *c));
        for (col, value) in &row {
            let p = Pos::new(*col, at);
            let value = chosen(&s, p, value)?;
            enter(&mut s.sheet, p, &value);
        }
        json.push(json!({"row": at + 1}));
        let cells: Vec<String> = row
            .iter()
            .map(|(c, _)| {
                let p = Pos::new(*c, at);
                format!("{} {}", s.name(*c), s.sheet.input(p))
            })
            .collect();
        lines.push(format!("row {}: {}", at + 1, cells.join(", ")));
    }
    s.run();
    let what = format!("Add {} at the end", count(json.len(), "row"));
    finish(&mut s, a, &json, &lines, &what)
}

fn is_currency_column(sheet: &Sheet, col: u32) -> bool {
    sheet.columns.values().any(|c| c.money == Money::From(col))
}

pub fn delete(a: &Args) -> Done {
    let mut s = Source::open(table_word(a)?)?;
    let mut rows = Vec::new();
    for w in &a.words[1..] {
        let n: u32 = w
            .parse()
            .map_err(|_| format!("{w:?} isn’t a row number."))?;
        if !s.data_rows().contains(&n.wrapping_sub(1)) {
            return Err(format!("There is no data in row {n}."));
        }
        rows.push(n - 1);
    }
    if a.has("where") {
        if !rows.is_empty() {
            return Err("Give row numbers or --where, not both.".into());
        }
        rows = s.filtered(a)?;
        guard(&s, a, &rows)?;
    }
    if rows.is_empty() {
        return Err("Which rows? Give their numbers, or --where.".into());
    }
    rows.sort_unstable();
    rows.dedup();
    let lines: Vec<String> = rows
        .iter()
        .map(|r| {
            let cells: Vec<String> = s
                .columns()
                .iter()
                .map(|c| s.sheet.input(Pos::new(*c, *r)).to_string())
                .collect();
            format!("row {}: {}", r + 1, cells.join(", "))
        })
        .collect();
    let json: Vec<Json> = rows.iter().map(|r| json!({"row": r + 1})).collect();
    for r in rows.iter().rev() {
        s.sheet.splice(Splice {
            cols: false,
            at: *r,
            count: -1,
        });
    }
    s.run();
    let what = format!("Delete {}", count(rows.len(), "row"));
    finish(&mut s, a, &json, &lines, &what)
}

pub fn sort(a: &Args) -> Done {
    let mut s = Source::open(table_word(a)?)?;
    let name = a
        .words
        .get(1)
        .ok_or("Which column? For example: tables sort prices.csv price")?;
    let col = s.column(name)?;
    let region = s
        .sheet
        .sort_region(Pos::new(col, s.data_rows().start))
        .ok_or("There aren’t two rows to sort.")?;
    let before = s.sheet.clone();
    let values = s.calc.values().clone();
    s.sheet.sort(region, col, a.has("desc"), &values);
    s.run();
    let json = if s.sheet == before {
        Vec::new()
    } else {
        vec![json!({"sorted": region.to_string(), "by": s.name(col)})]
    };
    let what = format!("Sort {}", count(region.rows() as usize, "row"));
    finish(&mut s, a, &json, &[], &what)
}

pub fn column(a: &Args) -> Done {
    let mut s = Source::open(table_word(a)?)?;
    let name = a.words.get(1).ok_or("Which column?")?;
    let before = s.sheet.clone();
    let rows = s.data_rows();
    let col = match s.column(name) {
        Ok(c) => c,
        Err(e) => {
            if !a.has("formula") {
                return Err(e);
            }
            if !s.sheet.header {
                return Err("This table has no headings to add one to.".into());
            }
            // Beside the last column with a heading.
            let next = s.columns().last().map_or(0, |c| c + 1);
            s.sheet.enter(Pos::new(next, 0), name);
            next
        }
    };
    let mut lines = Vec::new();
    if a.has("remove") {
        s.sheet.splice(Splice {
            cols: true,
            at: col,
            count: -1,
        });
        lines.push(format!("Took out {name}."));
    }
    if let Some(f) = a.get("formula") {
        let f = tidy(&if f.starts_with('=') {
            f.into()
        } else {
            format!("={f}")
        });
        let f = land(&f, s.sheet.data().1);
        for r in rows.clone() {
            let p = Pos::new(col, r);
            let style = s.sheet.style(p);
            let input = crate::engine::parse::shift_input(&f, 0, i64::from(r - rows.start));
            s.sheet.put(
                p,
                Cell {
                    input: input.into(),
                    style,
                },
            );
        }
        lines.push(format!("{name} is {f}"));
    }
    let mut c = s.sheet.columns.get(&col).copied().unwrap_or_default();
    if let Some(f) = a.get("format") {
        let kind = Kind::named(f)?;
        c.format = kind.format();
        c.chosen = true;
        if !matches!(kind, Kind::Currency | Kind::Auto) {
            c.money = Money::None;
        }
        lines.push(format!("{name} shows as {f}"));
    }
    if let Some(m) = a.get("currency") {
        c.money = match s.column(m) {
            Ok(from) => Money::From(from),
            Err(_) => Money::Is(currency(m)?),
        };
        c.format = Format::Currency;
        c.chosen = true;
        lines.push(format!("{name} is in {m}"));
    }
    if let Some(d) = a.number("decimals")? {
        c.decimals = Some(d.min(10) as u8);
        lines.push(format!("{name} shows {}", count(d.min(10), "decimal")));
    }
    if a.has("hide") || a.has("unhide") {
        c.hidden = a.has("hide");
        lines.push(format!(
            "{name} is {}",
            if c.hidden { "hidden" } else { "shown" }
        ));
    }
    if !a.has("remove") && c != s.sheet.columns.get(&col).copied().unwrap_or_default() {
        std::rc::Rc::make_mut(&mut s.sheet.columns).insert(col, c);
    }
    match a.get("width") {
        None => {}
        Some("auto") => s.sheet.reset_width(col),
        Some(w) => {
            let w: f32 = w.parse().map_err(|_| "--width needs a number or auto.")?;
            s.sheet.set_width(col, w);
        }
    }
    if let Some(f) = a.get("filter") {
        let test = (f != "none" && !f.is_empty()).then(|| Filter::parse(f));
        s.sheet.set_filter(col, test);
        lines.push(format!("{name} is filtered by {f}"));
    }
    let dress = [
        "title", "show", "color", "badges", "wrap", "no-wrap", "choices",
    ];
    if dress.iter().any(|f| a.has(f)) {
        let look = std::rc::Rc::make_mut(&mut s.sheet.look);
        let k = look.column(col);
        if a.has("wrap") || a.has("no-wrap") {
            k.wrap = a.has("wrap");
            let how = if k.wrap {
                "goes on under itself"
            } else {
                "stays on one line"
            };
            lines.push(format!("Long text in {name} {how}"));
        }
        if a.has("choices") {
            k.choices = a.list("choices");
            k.choices.retain(|c| c != "none");
            lines.push(if k.choices.is_empty() {
                format!("{name} takes anything")
            } else {
                format!("{name} is picked from {}", k.choices.join(", "))
            });
        }
        if let Some(w) = a.get("title") {
            k.title = (w != "none").then(|| w.to_string());
            lines.push(format!("{name} is headed {w}"));
        }
        if let Some(w) = a.get("show") {
            k.show = if w == "none" {
                None
            } else {
                Some(Show::named(w).ok_or_else(|| {
                    format!("Show it how? Use one of {}, none.", Show::WORDS.join(", "))
                })?)
            };
            lines.push(format!("{name} shows {w}"));
        }
        if let Some(w) = a.get("color") {
            k.color = tint(w)?;
            lines.push(format!("{name} is drawn in {w}"));
        }
        for pair in a.list("badges") {
            let (text, colour) = pair
                .split_once('=')
                .ok_or_else(|| format!("{pair:?} isn’t a badge. Write one like paid=green."))?;
            match tint(colour)? {
                Some(t) => k.badges.insert(text.trim().into(), t),
                None => k.badges.remove(text.trim()),
            };
            k.show = Some(Show::Badges);
            lines.push(format!("{text} is {colour}"));
        }
        look.tidy();
    }
    s.run();
    let json = if s.sheet == before {
        Vec::new()
    } else {
        vec![json!({"column": name, "changes": lines})]
    };
    let what = format!("Change the column {name}");
    finish(&mut s, a, &json, &lines, &what)
}

pub fn new(a: &Args) -> Done {
    let path = Path::new(table_word(a)?);
    if path.to_string_lossy().starts_with('@') {
        return Err("Give a file name, such as trips.csv.".into());
    }
    let headings: Vec<&str> = a.words[1..]
        .iter()
        .flat_map(|w| w.split(','))
        .map(str::trim)
        .filter(|w| !w.is_empty())
        .collect();
    if headings.is_empty() {
        return Err("Which columns? For example: tables new trips.csv date place cost_eur".into());
    }
    let settings = super::source::settings(Some(path))?;
    let (table, mut sheet) = Table::create(path)?;
    sheet.file = Some((headings.len() as u32, 1));
    for (c, h) in headings.iter().enumerate() {
        let cell = Cell {
            input: (*h).into(),
            ..Cell::default()
        };
        sheet.put(Pos::new(c as u32, 0), cell);
    }
    let mut s = Source::file(table, sheet, settings);
    s.save()?;
    text::note(&format!("Made {}.", path.display()));
    Ok(0)
}
