//! What a CSV file can't hold, kept beside it: `prices.view.toml` for `prices.csv`.
//!
//! Formulas, totals under the data, widths, filters and colours go here, in a form a person can
//! read and edit. Columns go by their headings and totals by how far under the data they are, so
//! rows another program adds to the file don't upset them.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use serde::{Deserialize, Serialize};

use crate::engine::filter::Filter;
use crate::engine::look::{Card, Chart, ColumnLook, Look, Reach, Rule, Show, Wear, is_formula};
use crate::engine::parse::{references, shift_input};
use crate::engine::refs::{Corner, MAX_COLS, MAX_ROWS, col_index};
use crate::engine::schema::{Column, Money};
use crate::engine::{Calc, Cell, Cur, Format, Pos, Rect, Sheet, Style, Tint, col_name};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct View {
    /// `false` for a file whose first row is data.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub header: Option<bool>,
    /// How many columns stay in view.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub freeze: Option<u32>,
    /// Above the cells.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// The colour of the headings, bands and bars.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accent: Option<Tint>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stripes: Option<bool>,
    /// `false` for no lines between cells.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lines: Option<bool>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub card: Vec<Card>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub chart: Vec<Chart>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub column: Vec<ColumnView>,
    /// Rows under the data, by how far under it they are, then by column.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub below: BTreeMap<String, BTreeMap<String, String>>,
    /// Other cells beside the data.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub cells: BTreeMap<String, String>,
    /// Formulas behind single cells of the file, which itself has their results.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub formulas: BTreeMap<String, Kept>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub style: Vec<StyleView>,
    /// Looks that follow what cells hold.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub rule: Vec<RuleView>,
}

/// Colours for the cells that pass a test, such as a loss in red for as long as it is one.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RuleView {
    /// A column's heading, or cells such as `B2:B9` and `D+8`.
    pub on: String,
    /// `< 0`, `= late`, or a formula such as `=[@due]<TODAY()`.
    pub when: String,
    /// Dresses the whole row.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub row: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<Tint>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<Tint>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub solid: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub bold: bool,
}

/// A formula, and what the file said when it was saved. If that has changed since, the file wins.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Kept {
    pub formula: String,
    pub value: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ColumnView {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The column's letter, for one without a heading of its own.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    /// Works out every row, written as for the first.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub formula: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format: Option<Kind>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub currency: Option<Cur>,
    /// The column that names each row's currency.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub currency_from: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decimals: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hidden: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub filter: Option<String>,
    /// What the heading says instead of the column's name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub show: Option<Show>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<Tint>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub badges: BTreeMap<String, Tint>,
    /// Long text goes on under itself, and the row grows.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wrap: Option<bool>,
    /// What there is to pick from.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<String>,
}

/// A column's format, by the name a person would write.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Auto,
    Text,
    Number,
    Currency,
    Percent,
    Date,
    DateTime,
}

impl Kind {
    pub const ALL: [(&str, Self); 7] = [
        ("auto", Self::Auto),
        ("text", Self::Text),
        ("number", Self::Number),
        ("currency", Self::Currency),
        ("percent", Self::Percent),
        ("date", Self::Date),
        ("datetime", Self::DateTime),
    ];

    pub fn named(word: &str) -> Result<Self, String> {
        (Self::ALL.iter())
            .find(|(n, _)| *n == word.to_lowercase())
            .map(|(_, k)| *k)
            .ok_or_else(|| {
                let all: Vec<&str> = Self::ALL.iter().map(|(n, _)| *n).collect();
                format!(
                    "There is no format {word:?}. Use one of {}.",
                    all.join(", ")
                )
            })
    }

    pub fn format(self) -> Format {
        match self {
            Self::Auto => Format::Auto,
            Self::Text => Format::Text,
            Self::Number => Format::Number,
            Self::Currency => Format::Currency,
            Self::Percent => Format::Percent,
            Self::Date => Format::Date,
            Self::DateTime => Format::DateTime,
        }
    }

    pub fn of(f: Format) -> Self {
        match f {
            Format::Auto => Self::Auto,
            Format::Text => Self::Text,
            Format::Number => Self::Number,
            Format::Currency => Self::Currency,
            Format::Percent => Self::Percent,
            Format::Date => Self::Date,
            Format::DateTime => Self::DateTime,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct StyleView {
    /// `B2:B9`, or `A+1:D+1` for the first row under the data.
    pub range: String,
    #[serde(flatten)]
    pub style: Style,
}

/// Where the view of a file is.
pub fn path_of(file: &Path) -> PathBuf {
    let stem = file.file_stem().unwrap_or_default().to_string_lossy();
    file.with_file_name(format!("{stem}.view.toml"))
}

/// A cell under the data as `B+1`, or anywhere else as `B7`.
fn name(p: Pos, rows: u32) -> String {
    if p.row >= rows {
        format!("{}+{}", col_name(p.col), p.row - rows + 1)
    } else {
        p.to_string()
    }
}

fn place(name: &str, rows: u32) -> Option<Pos> {
    let digits = name.find(|c: char| !c.is_ascii_alphabetic())?;
    let col = col_index(&name[..digits])?;
    let row = match name[digits..].strip_prefix('+') {
        Some(n) => rows.checked_add(n.parse::<u32>().ok()?.checked_sub(1)?)?,
        None => name[digits..].parse::<u32>().ok()?.checked_sub(1)?,
    };
    (col < MAX_COLS && row < MAX_ROWS).then(|| Pos::new(col, row))
}

/// A block as [`area`] reads it.
fn block(r: Rect, rows: u32) -> String {
    if r.is_single() {
        name(r.min, rows)
    } else {
        format!("{}:{}", name(r.min, rows), name(r.max, rows))
    }
}

fn area(range: &str, rows: u32) -> Option<Rect> {
    let (a, b) = range.split_once(':').unwrap_or((range, range));
    Some(Rect::new(place(a, rows)?, place(b, rows)?))
}

/// The columns by heading. Of several with the same one, the first has the name.
fn headings(sheet: &Sheet) -> BTreeMap<String, u32> {
    let mut out = BTreeMap::new();
    if sheet.header {
        for c in 0..sheet.used().0 {
            let heading = sheet.input(Pos::new(c, 0));
            if !heading.trim().is_empty() {
                out.entry(heading.to_string()).or_insert(c);
            }
        }
    }
    out
}

/// The style a cell gets from what's typed in it alone.
fn natural(input: &str) -> Style {
    let mut s = Sheet::default();
    let p = Pos::new(0, 0);
    s.enter(p, input);
    s.style(p)
}

impl View {
    pub fn parse(text: &str) -> Result<Self, String> {
        toml_edit::de::from_str(text).map_err(|e| e.to_string())
    }

    pub fn toml(&self) -> String {
        toml_edit::ser::to_string_pretty(self).expect("a view is plain tables")
    }

    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Adds what the view holds to a sheet fresh from its file.
    pub fn apply(&self, sheet: &mut Sheet) {
        let (cols, rows) = sheet.file.unwrap_or_default();
        let first = u32::from(sheet.header);
        sheet.freeze = self.freeze.unwrap_or(0).min(MAX_COLS);
        let mut look = Look {
            title: self.title.clone().unwrap_or_default(),
            note: self.note.clone().unwrap_or_default(),
            accent: self.accent,
            stripes: self.stripes.unwrap_or(false),
            bare: self.lines == Some(false),
            cards: self.card.clone(),
            charts: self.chart.clone(),
            columns: BTreeMap::new(),
            rules: Vec::new(),
        };
        look.formulas(|f| *f = land(f, rows));
        let mut names = headings(sheet);
        let mut next = cols;
        let mut found = Vec::new();
        for c in &self.column {
            let at = c.at.as_deref().and_then(col_index);
            let named = c.name.as_ref().and_then(|n| names.get(n).copied());
            let col = match (named, &c.name, at) {
                // Wherever its heading is now.
                (Some(col), ..) => col,
                (None, None, Some(at)) => at,
                (None, Some(_), at) if c.formula.is_some() => {
                    at.filter(|a| *a >= next).unwrap_or(next)
                }
                _ => continue,
            };
            if col >= MAX_COLS {
                continue;
            }
            if let Some(name) = &c.name
                && col >= cols
            {
                sheet.enter(Pos::new(col, 0), name);
                names.entry(name.clone()).or_insert(col);
            }
            next = next.max(col + 1);
            found.push((col, c));
        }
        for (col, c) in &found {
            let col = *col;
            if let Some(f) = &c.formula {
                let f = land(f, rows);
                for row in first..rows {
                    let input = shift_input(&f, 0, i64::from(row - first));
                    let p = Pos::new(col, row);
                    let style = sheet.style(p);
                    let cell = Cell {
                        input: input.into(),
                        style: Style {
                            format: if style.format == Format::Text {
                                Format::Auto
                            } else {
                                style.format
                            },
                            ..style
                        },
                    };
                    sheet.put(p, cell);
                }
            }
            if let Some(w) = c.width {
                sheet.set_width(col, w as f32);
            }
            if let Some(f) = &c.filter {
                sheet.set_filter(col, Some(Filter::parse(f)));
            }
            *look.column(col) = ColumnLook {
                title: c.title.clone(),
                show: c.show,
                color: c.color,
                badges: c.badges.clone(),
                wrap: c.wrap.unwrap_or(false),
                choices: c.choices.clone(),
            };
            let from = c.currency_from.as_ref().and_then(|n| names.get(n).copied());
            let columns = Rc::make_mut(&mut sheet.columns);
            let column = columns.entry(col).or_default();
            column.hidden = c.hidden.unwrap_or(false);
            column.decimals = c.decimals;
            if let Some(k) = c.format {
                column.format = k.format();
                column.chosen = true;
                if !matches!(k, Kind::Currency | Kind::Auto) {
                    column.money = Money::None;
                }
            }
            let money = from.map(Money::From).or(c.currency.map(Money::Is));
            if let Some(money) = money {
                (column.money, column.chosen) = (money, true);
            }
        }
        look.tidy();
        look.rules = (self.rule.iter())
            .filter_map(|r| {
                let col = names.get(&r.on).copied();
                // `$J` where there's no heading.
                let col = col.or_else(|| col_index(r.on.strip_prefix('$')?));
                let on = match col {
                    Some(c) => Reach::Column(c),
                    None => Reach::Cells(area(&r.on, rows)?),
                };
                Some(Rule {
                    on,
                    when: if is_formula(&r.when) {
                        land(&r.when, rows)
                    } else {
                        r.when.clone()
                    },
                    row: r.row,
                    wear: Wear {
                        color: r.color,
                        fill: r.fill,
                        solid: r.solid,
                        bold: r.bold,
                    },
                })
            })
            .collect();
        sheet.look = Rc::new(look);
        for (under, cells) in &self.below {
            let Some(n) = under.parse::<u32>().ok().filter(|n| *n > 0) else {
                continue;
            };
            for (name, input) in cells {
                let col = names.get(name).copied().or_else(|| {
                    // `$J` where there's no heading.
                    col_index(name.strip_prefix('$')?)
                });
                if let Some(col) = col {
                    sheet.enter(Pos::new(col, rows + n - 1), &land(input, rows));
                }
            }
        }
        for (at, input) in &self.cells {
            if let Some(p) = place(at, rows) {
                sheet.enter(p, &land(input, rows));
            }
        }
        for (at, kept) in &self.formulas {
            if let Some(p) = place(at, rows)
                && sheet.input(p) == kept.value
            {
                let mut cell = sheet.cell(p).cloned().unwrap_or_default();
                cell.input = land(&kept.formula, rows).into();
                sheet.put(p, cell);
            }
        }
        for s in &self.style {
            if let Some(r) = area(&s.range, rows) {
                sheet.restyle(r, |st| *st = s.style);
            }
        }
    }

    /// What a sheet has that its file won't. `inferred` is what its columns look like without
    /// anyone's say.
    pub fn of(sheet: &Sheet, calc: &Calc, inferred: &BTreeMap<u32, Column>, header: bool) -> Self {
        let end = sheet.data();
        let first = u32::from(sheet.header);
        let names = headings(sheet);
        let heading = |col: u32| {
            let name = sheet.input(Pos::new(col, 0));
            (names.get(name) == Some(&col)).then(|| name.to_string())
        };
        let mut look = (*sheet.look).clone();
        look.formulas(|f| {
            if f.starts_with('=') {
                *f = by_name(f, first, end.1, &heading);
            }
        });
        let words = |s: String| (!s.is_empty()).then_some(s);
        let mut out = Self {
            header: (sheet.header != header).then_some(sheet.header),
            freeze: (sheet.freeze > 0).then_some(sheet.freeze),
            title: words(look.title),
            note: words(look.note),
            accent: look.accent,
            stripes: look.stripes.then_some(true),
            lines: look.bare.then_some(false),
            card: look.cards,
            chart: look.charts,
            ..Self::default()
        };
        let mut done = BTreeSet::new();
        let mut next = end.0;
        let last = sheet
            .used()
            .0
            .max(sheet.widths().keys().next_back().map_or(0, |c| c + 1));
        for col in 0..last {
            let formula = same_formula(sheet, col, first, end.1);
            if formula.is_some() {
                done.extend((first..end.1).map(|r| Pos::new(col, r)));
            }
            let name = heading(col).filter(|_| {
                let of_file = col < end.0;
                if formula.is_some() && !of_file {
                    done.insert(Pos::new(col, 0));
                }
                of_file || formula.is_some()
            });
            let in_order = col < end.0 || (formula.is_some() && col == next);
            let column = sheet.columns.get(&col).copied().unwrap_or_default();
            let plain = inferred.get(&col).copied().unwrap_or_default();
            let dress = look.columns.remove(&col).unwrap_or_default();
            let mut c = ColumnView {
                title: dress.title,
                show: dress.show,
                color: dress.color,
                badges: dress.badges,
                wrap: dress.wrap.then_some(true),
                choices: dress.choices,
                at: (name.is_none() || !in_order).then(|| col_name(col)),
                name,
                decimals: column.decimals,
                width: sheet.widths().get(&col).map(|w| *w as u32),
                hidden: column.hidden.then_some(true),
                filter: sheet.filters.get(&col).map(ToString::to_string),
                formula: formula.map(|f| float(&f, end.1)),
                ..ColumnView::default()
            };
            if column.chosen && (column.format, column.money) != (plain.format, plain.money) {
                c.format = Some(Kind::of(column.format));
                match column.money {
                    Money::Is(cur) => c.currency = Some(cur),
                    Money::From(from) => c.currency_from = heading(from),
                    Money::None => {}
                }
            }
            if c.formula.is_some() && col >= end.0 {
                next = col + 1;
            }
            let bare = ColumnView {
                name: c.name.clone(),
                at: c.at.clone(),
                ..ColumnView::default()
            };
            if c != bare {
                out.column.push(c);
            }
        }
        for (p, cell) in sheet.cells() {
            if done.contains(p) || cell.input.is_empty() {
                continue;
            }
            let mut input = cell.input.to_string();
            if cell.is_formula() {
                input = by_name(&input, first, end.1, &heading);
            }
            if p.col < end.0 && p.row < end.1 {
                if cell.is_formula() {
                    let kept = Kept {
                        formula: input,
                        value: calc.plain(*p),
                    };
                    out.formulas.insert(p.to_string(), kept);
                }
            } else if p.row >= end.1 {
                let col = heading(p.col).unwrap_or_else(|| format!("${}", col_name(p.col)));
                let row = (p.row - end.1 + 1).to_string();
                out.below.entry(row).or_default().insert(col, input);
            } else {
                out.cells.insert(name(*p, end.1), input);
            }
        }
        out.style = styles(sheet, end);
        out.rule = (look.rules.into_iter())
            .map(|r| RuleView {
                on: match r.on {
                    Reach::Column(c) => heading(c).unwrap_or_else(|| format!("${}", col_name(c))),
                    Reach::Cells(a) => block(a, end.1),
                },
                when: r.when,
                row: r.row,
                color: r.wear.color,
                fill: r.wear.fill,
                solid: r.wear.solid,
                bold: r.wear.bold,
            })
            .collect();
        out
    }
}

/// A formula with every reference to all of a column's data written as the column's name, so it
/// keeps covering rows that other programs add.
fn by_name(input: &str, first: u32, end: u32, heading: &impl Fn(u32) -> Option<String>) -> String {
    let mut out = String::new();
    let mut last = 0;
    for (r, span) in references(input) {
        let r = r.rect();
        let whole =
            r.min.col == r.max.col && end > first && (r.min.row, r.max.row) == (first, end - 1);
        if let Some(name) = whole.then(|| heading(r.min.col)).flatten()
            && !name.contains(['[', ']', '@'])
            && end - first > 1
        {
            out.push_str(&input[last..span.start]);
            out.push_str(&format!("[{name}]"));
            last = span.end;
        }
    }
    float(&(out + &input[last..]), end)
}

/// A formula with references to rows under the data written by how far under it they are, such as
/// `{D+2}`, so they stay right when other programs add or remove rows.
fn float(input: &str, end: u32) -> String {
    let corner = |c: Corner| match (c.col, c.row) {
        (Some(col), Some(row)) if row.at >= end => {
            let fixed = |abs| if abs { "$" } else { "" };
            format!(
                "{{{}{}+{}{}}}",
                fixed(col.abs),
                col_name(col.at),
                fixed(row.abs),
                row.at - end + 1
            )
        }
        _ => c.to_string(),
    };
    let mut out = String::new();
    let mut last = 0;
    for (r, span) in references(input) {
        out.push_str(&input[last..span.start]);
        out.push_str(&corner(r.start));
        if let Some(c) = r.end {
            out.push(':');
            out.push_str(&corner(c));
        }
        last = span.end;
    }
    out + &input[last..]
}

/// What [`float`] wrote, as the sheet has it now.
pub fn land(input: &str, end: u32) -> String {
    if !input.starts_with('=') || !input.contains('{') {
        return input.into();
    }
    let mut out = String::new();
    let mut quote = None;
    let mut rest = input;
    while let Some(c) = rest.chars().next() {
        if quote.is_none() && c == '{' {
            let here = rest.find('}').and_then(|i| {
                let (col, row) = rest[1..i].split_once('+')?;
                let name = col.strip_prefix('$').unwrap_or(col);
                col_index(name)?;
                let (fixed, n) = row.strip_prefix('$').map_or(("", row), |n| ("$", n));
                let n: u32 = n.parse().ok().filter(|n| *n > 0)?;
                Some((i, format!("{col}{fixed}{}", end + n)))
            });
            if let Some((i, cell)) = here {
                out.push_str(&cell);
                rest = &rest[i + 1..];
                continue;
            }
        }
        match quote {
            Some(q) if q == c => quote = None,
            None if c == '"' || c == '\'' => quote = Some(c),
            _ => {}
        }
        out.push(c);
        rest = &rest[c.len_utf8()..];
    }
    out
}

/// The formula a whole column has, as written in its first row.
fn same_formula(sheet: &Sheet, col: u32, first: u32, end: u32) -> Option<String> {
    let at = |row: u32| sheet.cell(Pos::new(col, row)).filter(|c| c.is_formula());
    let top = at(first).filter(|_| end > first)?.input.to_string();
    (first + 1..end)
        .all(|r| at(r).is_some_and(|c| *c.input == *shift_input(&top, 0, i64::from(r - first))))
        .then_some(top)
}

/// Styles as the largest blocks that share them, down each column and then across.
fn styles(sheet: &Sheet, end: (u32, u32)) -> Vec<StyleView> {
    let mut runs: Vec<(Rect, Style)> = Vec::new();
    for (p, cell) in sheet.cells() {
        let of_file = p.col < end.0 && p.row < end.1;
        let mut plain = Style::default();
        if of_file && !cell.is_formula() && cell.input.starts_with('=') {
            // Text that only looks like a formula.
            plain.format = Format::Text;
        } else if !of_file {
            plain = natural(&cell.input);
        }
        if cell.style == plain {
            continue;
        }
        match runs.last_mut() {
            // Rows of the data and rows under it move apart, so no block spans both.
            Some((r, s))
                if *s == cell.style
                    && r.min.col == p.col
                    && r.max.row + 1 == p.row
                    && p.row != end.1 =>
            {
                r.max.row = p.row;
            }
            _ => runs.push((Rect::cell(*p), cell.style)),
        }
    }
    let mut blocks: Vec<(Rect, Style)> = Vec::new();
    for (r, s) in runs {
        let beside = blocks.iter_mut().find(|(b, t)| {
            *t == s
                && b.max.col + 1 == r.min.col
                && (b.min.row, b.max.row) == (r.min.row, r.max.row)
        });
        match beside {
            Some((b, _)) => b.max.col = r.max.col,
            None => blocks.push((r, s)),
        }
    }
    blocks
        .into_iter()
        .map(|(r, style)| StyleView {
            range: block(r, end.1),
            style,
        })
        .collect()
}
