//! `tables check`: mistakes a person would want to know about before trusting a table.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use serde_json::{Value as Json, json};

use super::Done;
use super::args::Args;
use super::look::{number, print_json};
use super::source::{From, Source};
use super::text::{self, count};
use crate::engine::look::Show;
use crate::engine::money;
use crate::engine::schema::Money;
use crate::engine::value::ErrorKind;
use crate::engine::{Cur, Format, On, Pos, Value, col_name, date, value};
use crate::files::{self, project};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Level {
    Error,
    Warning,
    Note,
}

struct Finding {
    level: Level,
    /// What sort of problem it is, to list a few of each.
    kind: &'static str,
    at: Option<Pos>,
    text: String,
}

#[derive(Default)]
struct Findings(Vec<Finding>);

impl Findings {
    fn add(&mut self, level: Level, kind: &'static str, at: impl Into<Option<Pos>>, text: String) {
        self.0.push(Finding {
            level,
            kind,
            at: at.into(),
            text,
        });
    }
}

/// Folders that hold other people's files.
const SKIP: [&str; 5] = ["node_modules", "target", "vendor", "venv", "__pycache__"];

fn gather(path: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    if !path.is_dir() {
        out.push(path.into());
        return Ok(());
    }
    let read =
        std::fs::read_dir(path).map_err(|e| format!("Can’t read {}: {e}", path.display()))?;
    let mut inside: Vec<PathBuf> = read.flatten().map(|e| e.path()).collect();
    inside.sort();
    for p in inside {
        let name = p.file_name().unwrap_or_default().to_string_lossy();
        if name.starts_with('.') || p.is_symlink() {
            continue;
        }
        if p.is_dir() {
            if !SKIP.contains(&&*name) {
                gather(&p, out)?;
            }
        } else if files::is_table(&p) {
            out.push(p);
        }
    }
    Ok(())
}

pub fn run(a: &Args) -> Done {
    if a.words.is_empty() {
        return Err("Which file or folder?".into());
    }
    let tolerance = match a.get("tolerance") {
        Some(t) => {
            t.trim_end_matches('%')
                .parse::<f64>()
                .map_err(|_| "--tolerance needs a percentage, such as 2.")?
                / 100.0
        }
        None => 0.02,
    };
    let each = a.number("each")?.unwrap_or(5).max(1);
    let mut names = Vec::new();
    for w in &a.words {
        if w.starts_with('@') {
            names.push(w.clone());
        } else {
            let mut found = Vec::new();
            gather(Path::new(w), &mut found)?;
            names.extend(found.iter().map(|p| p.to_string_lossy().into_owned()));
        }
    }
    let (mut errors, mut warnings) = (0, 0);
    let mut replies = Vec::new();
    for name in &names {
        let mut found = Findings::default();
        let mut source = None;
        match Source::open(name) {
            Ok(s) => {
                look(&s, tolerance, &mut found);
                source = Some(s);
            }
            Err(e) => found.add(Level::Error, "unreadable", None, e),
        }
        found
            .0
            .sort_by_key(|f| (f.level, f.kind, f.at.map(|p| (p.row, p.col))));
        errors += found.0.iter().filter(|f| f.level == Level::Error).count();
        warnings += found.0.iter().filter(|f| f.level == Level::Warning).count();
        if a.has("json") {
            replies.push(
                json!({"file": name, "problems": found.0.iter().map(reply).collect::<Vec<_>>()}),
            );
            continue;
        }
        if found.0.is_empty() {
            continue;
        }
        text::out(&(text::bold(name) + "\n"));
        let mut seen: BTreeMap<&str, usize> = BTreeMap::new();
        for f in &found.0 {
            let n = seen.entry(f.kind).or_default();
            *n += 1;
            if *n > each {
                continue;
            }
            let mark = match f.level {
                Level::Error => text::red("error  "),
                Level::Warning => text::yellow("warning"),
                Level::Note => text::dim("note   "),
            };
            let at = f.at.map_or(String::new(), |p| {
                let label = source
                    .as_ref()
                    .map_or(String::new(), |s| format!(" {}", s.name(p.col)));
                format!("{p}{label}: ")
            });
            text::out(&format!("  {mark}  {at}{}\n", f.text));
        }
        for (kind, n) in seen.iter().filter(|(_, n)| **n > each) {
            text::out(&text::dim(&format!(
                "           and {} more: {kind}\n",
                n - each
            )));
        }
    }
    if a.has("json") {
        print_json(&json!({"files": replies, "errors": errors, "warnings": warnings}));
    } else {
        text::out(&format!(
            "{}: {}, {}.\n",
            count(names.len(), "file"),
            count(errors, "error"),
            count(warnings, "warning")
        ));
    }
    Ok(u8::from(errors > 0 || (warnings > 0 && a.has("strict"))))
}

fn reply(f: &Finding) -> Json {
    json!({
        "level": match f.level {
            Level::Error => "error",
            Level::Warning => "warning",
            Level::Note => "note",
        },
        "kind": f.kind,
        "cell": f.at.map(|p| p.to_string()),
        "text": f.text,
    })
}

fn look(s: &Source, tolerance: f64, out: &mut Findings) {
    headings(s, out);
    formulas(s, out);
    figures(s, out);
    values(s, out);
    choices(s, out);
    links(s, out);
    currencies(s, out);
    conversions(s, tolerance, out);
    for w in project::load_rates(&s.settings.rates).1 {
        out.add(Level::Error, "rate files", None, w);
    }
}

fn headings(s: &Source, out: &mut Findings) {
    if !s.sheet.header {
        return;
    }
    let mut seen: HashMap<String, u32> = HashMap::new();
    for c in 0..s.sheet.data().0 {
        let h = s.heading(c);
        let at = Pos::new(c, 0);
        if h.is_empty() {
            if s.data_rows()
                .any(|r| !s.sheet.input(Pos::new(c, r)).is_empty())
            {
                out.add(
                    Level::Warning,
                    "headings",
                    at,
                    "This column has data but no heading.".into(),
                );
            }
        } else if let Some(first) = seen.get(&h.to_lowercase()) {
            let text = format!(
                "Column {} is also called {h:?}. Names mean the first.",
                col_name(*first)
            );
            out.add(Level::Warning, "headings", at, text);
        } else {
            seen.insert(h.to_lowercase(), c);
        }
    }
}

fn formulas(s: &Source, out: &mut Findings) {
    for (p, c) in s.calc.values() {
        let Value::Err(e) = &c.value else { continue };
        let input = s.sheet.input(*p);
        if !input.starts_with('=') {
            continue;
        }
        let kind = match e {
            ErrorKind::Currency => "mixed currencies",
            ErrorKind::Rate => "missing rates",
            _ => "formula errors",
        };
        out.add(
            Level::Error,
            kind,
            *p,
            format!("{} in {input}. {}", e.text(), e.explain()),
        );
    }
}

/// Cards and charts that say what went wrong instead of a number.
fn figures(s: &Source, out: &mut Findings) {
    let (look, top) = (&s.sheet.look, &s.calc.top);
    for (c, shown) in look.cards.iter().zip(&top.cards) {
        for (part, f) in [("card", &shown.value), ("note on the card", &shown.note)] {
            if let Value::Err(e) = &f.value {
                let text = format!("The {part} {:?} is {}. {}", c.label, e.text(), e.explain());
                out.add(Level::Error, "cards", None, text);
            }
        }
    }
    for (c, plot) in look.charts.iter().zip(&top.plots) {
        if let Some(e) = &plot.error {
            let text = format!("The chart {:?} can’t be drawn. {e}", c.title);
            out.add(Level::Error, "charts", None, text);
        } else if plot.is_empty() && s.data_rows().next().is_some() {
            let text = format!("The chart {:?} holds only zeros and blanks.", c.title);
            out.add(Level::Warning, "charts", None, text);
        }
    }
}

/// Text among numbers, and dates that aren't.
fn values(s: &Source, out: &mut Findings) {
    let columns = s.sheet.data().0;
    for c in 0..columns {
        let shape = s.sheet.columns.get(&c).copied().unwrap_or_default();
        if shape.format == Format::Text {
            continue;
        }
        let dates = matches!(shape.format, Format::Date | Format::DateTime);
        let (mut good, mut bad) = (0, Vec::new());
        for r in s.data_rows() {
            let p = Pos::new(c, r);
            if s.sheet.input(p).starts_with('=') {
                continue;
            }
            match s.calc.value(p) {
                Value::Empty => {}
                Value::Text(t) if t.trim().is_empty() => {}
                Value::Text(_) => bad.push(p),
                _ => good += 1,
            }
        }
        // Text and numbers in like measure is just a column of words.
        if good < 4 * bad.len().max(1) {
            continue;
        }
        for p in bad {
            let input = s.sheet.input(p);
            let what = if dates { "a date" } else { "a number" };
            out.add(
                Level::Warning,
                "odd values",
                p,
                format!("{input:?} isn’t {what}, unlike the rest of the column."),
            );
        }
    }
}

/// Values that aren't in the list their column is picked from.
fn choices(s: &Source, out: &mut Findings) {
    for (c, k) in &s.sheet.look.columns {
        if k.choices.is_empty() {
            continue;
        }
        for r in s.data_rows() {
            let p = Pos::new(*c, r);
            let input = s.sheet.input(p);
            let known = k.choices.iter().any(|o| o == input);
            if known || input.trim().is_empty() || input.starts_with('=') {
                continue;
            }
            let text = format!("{input:?} isn’t one of {}.", k.choices.join(", "));
            out.add(Level::Warning, "not one of the choices", p, text);
        }
    }
}

/// Files that cards and columns lead to, and that aren't there.
fn links(s: &Source, out: &mut Findings) {
    let From::File(table) = &s.from else { return };
    let dir = table.path.parent().unwrap_or(Path::new("/"));
    let gone = |name: &str| {
        let name = name.trim();
        let page = name.starts_with("https://") || name.starts_with("http://");
        !name.is_empty()
            && !page
            && !dir.join(name).is_file()
            && !dir.join(format!("{name}.csv")).is_file()
    };
    for c in &s.sheet.look.cards {
        if gone(&c.link) {
            let text = format!(
                "The card {:?} links to {}, which isn’t there.",
                c.label, c.link
            );
            out.add(Level::Warning, "links", None, text);
        }
    }
    for (c, k) in &s.sheet.look.columns {
        if k.show != Some(Show::Links) {
            continue;
        }
        for r in s.data_rows() {
            let p = Pos::new(*c, r);
            if let Value::Text(name) = s.calc.value(p)
                && gone(&name)
            {
                out.add(Level::Warning, "links", p, format!("{name} isn’t there."));
            }
        }
    }
}

fn currencies(s: &Source, out: &mut Findings) {
    let mut asked = Vec::new();
    for (c, shape) in s.sheet.columns.iter() {
        let Money::From(from) = shape.money else {
            continue;
        };
        let mut bare = Vec::new();
        for r in s.data_rows() {
            if s.calc
                .value(Pos::new(*c, r))
                .number()
                .is_some_and(|n| n != 0.0)
                && s.sheet.currency_at(from, r).is_none()
            {
                bare.push(r);
            }
        }
        for r in bare {
            let text = format!("This amount has no currency: {} is empty.", s.name(from));
            out.add(
                Level::Warning,
                "amounts without a currency",
                Pos::new(*c, r),
                text,
            );
        }
        if !asked.contains(&from) {
            asked.push(from);
            let mut unknown: BTreeMap<String, (u32, usize)> = BTreeMap::new();
            for r in s.data_rows() {
                if let Some(cur) = s.sheet.currency_at(from, r)
                    && Cur::known(cur.code()).is_none()
                {
                    unknown.entry(cur.to_string()).or_insert((r, 0)).1 += 1;
                }
            }
            for (code, (r, n)) in unknown {
                let text = format!(
                    "{code} isn’t a currency code Tables knows ({}).",
                    count(n, "row")
                );
                out.add(Level::Note, "unknown currencies", Pos::new(from, r), text);
            }
        }
    }
}

/// Columns that say what an amount is in another currency, against the rate of the day.
fn conversions(s: &Source, tolerance: f64, out: &mut Findings) {
    let amounts: Vec<(u32, Money, Vec<String>)> = s
        .sheet
        .columns
        .iter()
        .filter(|(_, c)| c.money != Money::None)
        .map(|(c, shape)| {
            let words = money::words(&s.heading(*c));
            let mut plain: Vec<String> = words
                .into_iter()
                .filter(|w| Cur::known(w).is_none())
                .collect();
            plain.sort();
            (*c, shape.money, plain)
        })
        .collect();
    let mut pairs = Vec::new();
    for (to_col, money, words) in &amounts {
        let Money::Is(to) = money else { continue };
        // `amount_eur` next to `amount`, and never two that name currencies of their own twice.
        let from = amounts
            .iter()
            .find(|(c, m, w)| c != to_col && w == words && matches!(m, Money::From(_)))
            .or_else(|| {
                amounts.iter().find(|(c, m, w)| {
                    c != to_col && w == words && matches!(m, Money::Is(x) if x != to) && c < to_col
                })
            });
        if let Some((from, ..)) = from {
            pairs.push((*from, *to_col, *to));
        }
    }
    if pairs.is_empty() {
        return;
    }
    let Some(date_col) = s.sheet.date_column() else {
        let names: Vec<String> = pairs.iter().map(|(_, c, _)| s.name(*c)).collect();
        let why = if s.sheet.date_columns().is_empty() {
            "the table has no dates"
        } else {
            "it has several date columns"
        };
        let text = format!(
            "Can’t check {} against exchange rates: {why}.",
            names.join(", ")
        );
        out.add(Level::Note, "unchecked conversions", None, text);
        return;
    };
    for (from, to_col, to) in pairs {
        let mut missing: BTreeMap<Cur, (u32, usize)> = BTreeMap::new();
        for r in s.data_rows() {
            let (a, b) = (Pos::new(from, r), Pos::new(to_col, r));
            let (Value::Money(n, cur), Some(given)) = (s.calc.value(a), s.calc.value(b).number())
            else {
                continue;
            };
            if n == 0.0 {
                continue;
            }
            let Ok((due, rate)) = s.calc.convert(a, to, On::Column(date_col)) else {
                missing.entry(cur).or_insert((r, 0)).1 += 1;
                continue;
            };
            // Rounding to cents isn't a mistake, however small the amount.
            let off = (due - given).abs();
            if off > due.abs() * tolerance && off > 0.02 {
                let show = |n: f64, c| value::display(&Value::Money(n, c), Format::Currency, None);
                let far = if due == 0.0 {
                    0.0
                } else {
                    (given / due - 1.0) * 100.0
                };
                let text = format!(
                    "{} is {}, but {} at {} (rate of {}) is {}: {}{}% off.",
                    s.name(to_col),
                    show(given, to),
                    show(n, cur),
                    value::general(rate.rate, 6),
                    date::iso(rate.day as f64),
                    show(due, to),
                    if far > 0.0 { "+" } else { "" },
                    number(value::round_half_up(far, 1)),
                );
                out.add(Level::Warning, "conversions that don't add up", b, text);
            }
        }
        for (cur, (r, n)) in missing {
            let text = format!(
                "No rate for {cur} here, so {} can’t be checked.",
                count(n, "amount")
            );
            out.add(Level::Note, "missing rates", Pos::new(from, r), text);
        }
    }
}
