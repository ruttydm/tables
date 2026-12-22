//! Commands for how a table looks: `style`, `look`, `card` and `chart`.

use std::rc::Rc;

use serde_json::json;

use super::Done;
use super::args::Args;
use super::edit::finish;
use super::source::Source;
use super::table_word;
use crate::edit::tidy;
use crate::engine::look::{Chart, ChartKind, Line, Look, Reach, Rule, Wear, is_formula};
use crate::engine::refs::col_index;
use crate::engine::{Format, HAlign, Pos, Rect, Style, Tint};
use crate::files::view::{Kind, land};

fn choose(what: &str, word: &str, all: &[&str]) -> String {
    format!(
        "There is no {what} {word:?}. Use one of {}.",
        all.join(", ")
    )
}

pub fn tint(word: &str) -> Result<Option<Tint>, String> {
    if word == "none" {
        return Ok(None);
    }
    Tint::named(word).map(Some).ok_or_else(|| {
        let all: Vec<String> = (Tint::ALL.into_iter())
            .chain([Tint::Accent])
            .map(|t| t.name().to_lowercase())
            .collect();
        let mut all: Vec<&str> = all.iter().map(String::as_str).collect();
        all.push("none");
        choose("colour", word, &all)
    })
}

fn switch(name: &str, word: &str) -> Result<bool, String> {
    match word {
        "on" | "yes" | "true" => Ok(true),
        "off" | "no" | "false" => Ok(false),
        _ => Err(format!("--{name} is on or off.")),
    }
}

/// `B2:D9`, or `B+2:F+2` for a row under the data.
pub fn cells(s: &Source, word: &str) -> Option<Rect> {
    let rows = s.sheet.data().1;
    let place = |w: &str| -> Option<Pos> {
        let digits = w.find(|c: char| !c.is_ascii_alphabetic())?;
        let col = col_index(&w[..digits])?;
        let row = match w[digits..].strip_prefix('+') {
            Some(n) => rows + n.parse::<u32>().ok()?.checked_sub(1)?,
            None => w[digits..].parse::<u32>().ok()?.checked_sub(1)?,
        };
        (row < crate::engine::refs::MAX_ROWS).then(|| Pos::new(col, row))
    };
    let (a, b) = word.split_once(':').unwrap_or((word, word));
    Some(Rect::new(place(a)?, place(b)?))
}

/// The same, or a column's heading for its data.
fn area(s: &Source, word: &str) -> Result<Rect, String> {
    if let Some(r) = cells(s, word) {
        return Ok(r);
    }
    let col = s
        .column(word)
        .map_err(|e| format!("{word:?} isn’t a range such as B2:D9 or B+2:F+2. {e}"))?;
    let rows = s.data_rows();
    Ok(Rect::new(
        Pos::new(col, rows.start),
        Pos::new(col, rows.end.max(rows.start + 1) - 1),
    ))
}

type Edit = Box<dyn Fn(&mut Style)>;

pub fn style(a: &Args) -> Done {
    let mut s = Source::open(table_word(a)?)?;
    let ranges = a.words[1..]
        .iter()
        .map(|w| area(&s, w))
        .collect::<Result<Vec<_>, _>>()?;
    if ranges.is_empty() {
        return Err("Which cells? For example: tables style prices.csv B+2:F+2 --bold".into());
    }
    let mut edits: Vec<Edit> = Vec::new();
    if a.has("clear") {
        edits.push(Box::new(|st| *st = Style::default()));
    }
    for (name, on) in [("bold", true), ("no-bold", false)] {
        if a.has(name) {
            edits.push(Box::new(move |st| st.bold = on));
        }
    }
    if a.has("italic") {
        edits.push(Box::new(|st| st.italic = true));
    }
    if a.has("solid") {
        edits.push(Box::new(|st| st.solid = true));
    }
    if let Some(w) = a.get("fill") {
        let t = tint(w)?;
        let solid = a.has("solid");
        edits.push(Box::new(move |st| (st.fill, st.solid) = (t, solid)));
    }
    if let Some(w) = a.get("color") {
        let t = tint(w)?;
        edits.push(Box::new(move |st| st.color = t));
    }
    if let Some(w) = a.get("line") {
        let line = (w != "none")
            .then(|| Line::named(w).ok_or_else(|| choose("line", w, Line::WORDS)))
            .transpose()?;
        edits.push(Box::new(move |st| st.line = line));
    }
    if let Some(w) = a.get("align") {
        let to = match w {
            "left" => Some(HAlign::Left),
            "center" => Some(HAlign::Center),
            "right" => Some(HAlign::Right),
            "none" => None,
            _ => return Err(choose("side", w, &["left", "center", "right", "none"])),
        };
        edits.push(Box::new(move |st| st.align = to));
    }
    if let Some(n) = a.number("size")? {
        if !(8..=60).contains(&n) {
            return Err("--size goes from 8 to 60. Usual text is 13.".into());
        }
        let size = (n != 13).then_some(n as u8);
        edits.push(Box::new(move |st| st.size = size));
    }
    if let Some(n) = a.number("decimals")? {
        edits.push(Box::new(move |st| st.decimals = Some(n.min(10) as u8)));
    }
    if let Some(w) = a.get("format") {
        let kind = Kind::named(w)?;
        let format = kind.format();
        if format == Format::Currency {
            return Err("Write the amount with its currency, or give the column one: tables column FILE COLUMN --currency EUR.".into());
        }
        edits.push(Box::new(move |st| st.format = format));
    }
    if edits.is_empty() {
        return Err("Say how they should look, such as --bold or --fill green. `tables help style` lists it all.".into());
    }
    let before = s.sheet.clone();
    for r in &ranges {
        s.sheet.restyle(*r, |st| edits.iter().for_each(|e| e(st)));
    }
    s.run();
    let json = if s.sheet == before {
        Vec::new()
    } else {
        ranges
            .iter()
            .map(|r| json!({"styled": r.to_string()}))
            .collect()
    };
    finish(&mut s, a, &json, &[], "Change how it looks")
}

/// Changes the look and saves it.
fn relook(mut s: Source, a: &Args, what: &str, f: impl FnOnce(&mut Look)) -> Done {
    let before = s.sheet.look.clone();
    f(Rc::make_mut(&mut s.sheet.look));
    Rc::make_mut(&mut s.sheet.look).tidy();
    s.run();
    for (i, p) in s.calc.top.plots.iter().enumerate() {
        if let Some(e) = &p.error {
            let title = &s.sheet.look.charts[i].title;
            super::text::note(&format!("The chart {title:?} can’t be drawn. {e}"));
        }
    }
    for (i, c) in s.calc.top.cards.iter().enumerate() {
        for v in [&c.value, &c.note] {
            if let crate::engine::Value::Err(e) = v.value {
                let label = &s.sheet.look.cards[i].label;
                super::text::note(&format!(
                    "The card {label:?} shows {}: {}",
                    e.text(),
                    e.explain()
                ));
            }
        }
    }
    for (r, wrong) in s.sheet.look.rules.iter().zip(&s.calc.top.wrong) {
        if let Some(e) = wrong {
            super::text::note(&format!(
                "The rule {:?} gives {}: {}",
                r.when,
                e.text(),
                e.explain()
            ));
        }
    }
    let json = if s.sheet.look == before {
        Vec::new()
    } else {
        vec![json!({"look": what})]
    };
    finish(&mut s, a, &json, &[], what)
}

pub fn look(a: &Args) -> Done {
    let mut s = Source::open(table_word(a)?)?;
    let accent = a.get("accent").map(tint).transpose()?;
    let stripes = a.get("stripes").map(|w| switch("stripes", w)).transpose()?;
    let lines = a.get("lines").map(|w| switch("lines", w)).transpose()?;
    if let Some(n) = a.number("freeze")? {
        s.sheet.freeze = (n as u32).min(s.sheet.used().0);
    }
    let text = |name: &str| {
        a.get(name)
            .map(|w| if w == "none" { "" } else { w }.to_string())
    };
    let (title, note) = (text("title"), text("note"));
    if a.has("freeze") {
        // Not part of the look, so it needs a change of its own to be saved.
        let json = [json!({"freeze": s.sheet.freeze})];
        if title.is_none()
            && note.is_none()
            && accent.is_none()
            && stripes.is_none()
            && lines.is_none()
        {
            s.run();
            return finish(&mut s, a, &json, &[], "Change how it looks");
        }
    }
    relook(s, a, "Change how it looks", |l| {
        if let Some(w) = title {
            l.title = w;
        }
        if let Some(w) = note {
            l.note = w;
        }
        if let Some(t) = accent {
            l.accent = t;
        }
        if let Some(on) = stripes {
            l.stripes = on;
        }
        if let Some(on) = lines {
            l.bare = !on;
        }
    })
}

/// A formula as the sheet has it: `D+2` is a cell under the data when in braces.
fn formula(s: &Source, word: &str) -> String {
    if word.starts_with('=') {
        land(&tidy(word), s.sheet.data().1)
    } else {
        word.into()
    }
}

pub fn card(a: &Args) -> Done {
    let s = Source::open(table_word(a)?)?;
    let label = a
        .words
        .get(1)
        .ok_or("Which card? For example: tables card prices.csv Total '=SUM(price)'")?
        .clone();
    let at = s.sheet.look.cards.iter().position(|c| c.label == label);
    if a.has("remove") {
        let i = at.ok_or_else(|| format!("There is no card {label:?}."))?;
        return relook(s, a, "Remove the card", |l| {
            l.cards.remove(i);
        });
    }
    let mut card = at
        .map(|i| s.sheet.look.cards[i].clone())
        .unwrap_or_default();
    card.label = label;
    match a.words.get(2) {
        Some(f) => card.value = formula(&s, f),
        None if at.is_none() => {
            return Err("What does it show? Give a formula, such as '=SUM(price)'.".into());
        }
        None => {}
    }
    if let Some(n) = a.get("note") {
        card.note = if n == "none" {
            String::new()
        } else {
            formula(&s, n)
        };
    }
    if let Some(w) = a.get("color") {
        card.color = tint(w)?;
    }
    if let Some(n) = a.number("decimals")? {
        card.decimals = Some(n.min(10) as u8);
    }
    card.percent |= a.has("percent");
    if let Some(w) = a.get("signs") {
        card.signs = match w {
            "none" => String::new(),
            "value" => w.into(),
            f if f.starts_with('=') => formula(&s, f),
            _ => {
                return Err("--signs is value, none, or a formula such as '=B2-C2'.".into());
            }
        };
    }
    if let Some(w) = a.get("link") {
        card.link = if w == "none" { String::new() } else { w.into() };
    }
    relook(s, a, "Change the card", |l| match at {
        Some(i) => l.cards[i] = card,
        None => l.cards.push(card),
    })
}

pub fn rule(a: &Args) -> Done {
    let s = Source::open(table_word(a)?)?;
    if a.has("clear") {
        return relook(s, a, "Remove the rules", |l| l.rules.clear());
    }
    let count = s.sheet.look.rules.len();
    if let Some(n) = a.number("remove")? {
        if n == 0 || n > count {
            return Err(format!("There is no rule {n}. There are {count}."));
        }
        return relook(s, a, "Remove the rule", |l| {
            l.rules.remove(n - 1);
        });
    }
    let (Some(on), Some(when)) = (a.get("on"), a.get("when")) else {
        if a.has("on") || a.has("when") {
            return Err("A rule needs both --on CELLS and --when TEST.".into());
        }
        list_rules(&s);
        return Ok(0);
    };
    let reach = match s.column(on) {
        Ok(c) => Reach::Column(c),
        Err(e) => Reach::Cells(
            cells(&s, on).ok_or_else(|| format!("{on:?} isn’t a column or a range. {e}"))?,
        ),
    };
    let wear = Wear {
        color: a.get("color").map(tint).transpose()?.flatten(),
        fill: a.get("fill").map(tint).transpose()?.flatten(),
        solid: a.has("solid"),
        bold: a.has("bold"),
    };
    if wear == Wear::default() {
        return Err("Say how the cells that pass should look: --color, --fill or --bold.".into());
    }
    let rule = Rule {
        on: reach,
        when: if is_formula(when) {
            formula(&s, when)
        } else {
            when.into()
        },
        row: a.has("row"),
        wear,
    };
    let same = |r: &Rule| (r.on, &r.when, r.row) == (rule.on, &rule.when, rule.row);
    let at = s.sheet.look.rules.iter().position(same);
    relook(s, a, "Change the rules", |l| match at {
        Some(i) => l.rules[i] = rule,
        None => l.rules.push(rule),
    })
}

/// Each rule with its number, and how many cells it is about now.
fn list_rules(s: &Source) {
    if s.sheet.look.rules.is_empty() {
        super::text::note(
            "There are no rules. For example: tables rule prices.csv --on change --when '< 0' --color red",
        );
    }
    for (i, r) in s.sheet.look.rules.iter().enumerate() {
        let on = match r.on {
            Reach::Column(c) => s.name(c),
            Reach::Cells(r) => r.to_string(),
        };
        let mut how: Vec<String> = Vec::new();
        let named = |t: Tint| t.name().to_lowercase();
        how.extend(r.wear.color.map(|c| format!("{} text", named(c))));
        how.extend(r.wear.fill.map(|c| {
            let solid = if r.wear.solid { "solid " } else { "" };
            format!("{solid}{} fill", named(c))
        }));
        how.extend(r.wear.bold.then(|| "bold".to_string()));
        super::text::out(&format!(
            "{}  {on} {}: {}{}\n",
            i + 1,
            r.when,
            how.join(", "),
            if r.row { ", the whole row" } else { "" },
        ));
    }
}

pub fn chart(a: &Args) -> Done {
    let s = Source::open(table_word(a)?)?;
    let title = a
        .words
        .get(1)
        .ok_or("What is the chart called? For example: tables chart prices.csv Prices --labels name --values price")?
        .clone();
    let at = s.sheet.look.charts.iter().position(|c| c.title == title);
    if a.has("remove") {
        let i = at.ok_or_else(|| format!("There is no chart {title:?}."))?;
        return relook(s, a, "Remove the chart", |l| {
            l.charts.remove(i);
        });
    }
    let old = at.map(|i| s.sheet.look.charts[i].clone());
    let kind = match a.get("kind") {
        Some(w) => ChartKind::named(w).ok_or_else(|| choose("chart", w, ChartKind::WORDS))?,
        None => old.as_ref().map_or(ChartKind::Bars, |c| c.kind),
    };
    let mut chart = old.unwrap_or(Chart {
        title,
        kind,
        labels: String::new(),
        values: Vec::new(),
        names: Vec::new(),
        colors: Vec::new(),
    });
    chart.kind = kind;
    // A name that is no column is a mistake better said now.
    let part = |w: &str| -> Result<String, String> {
        if w.starts_with('=') {
            Ok(formula(&s, w))
        } else {
            s.column(w).map(|c| s.name(c))
        }
    };
    if let Some(w) = a.get("labels") {
        chart.labels = part(w)?;
    }
    if a.has("values") {
        // Not split at commas, which formulas have.
        chart.values = (a.all("values").iter())
            .map(|w| part(w))
            .collect::<Result<_, _>>()?;
    }
    if a.has("names") {
        chart.names = a.list("names");
    }
    if a.has("colors") {
        chart.colors = (a.list("colors").iter())
            .filter_map(|w| tint(w).transpose())
            .collect::<Result<_, _>>()?;
    }
    if chart.labels.is_empty() || chart.values.is_empty() {
        return Err("Say what it draws: --labels COLUMN --values COLUMN.".into());
    }
    relook(s, a, "Change the chart", |l| match at {
        Some(i) => l.charts[i] = chart,
        None => l.charts.push(chart),
    })
}
