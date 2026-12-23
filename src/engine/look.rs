//! How a whole table looks: a title, figures and charts above it, bands of colour, and columns
//! that draw their numbers as bars. None of it changes what the cells hold.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::parse::splice_input;
use super::refs::{Pos, Rect, Splice};
use super::sheet::Tint;
use super::value::{self, ErrorKind, Format, Value};

fn is_default<T: Default + PartialEq>(v: &T) -> bool {
    *v == T::default()
}

/// A named choice with the words for it in files and on the command line.
macro_rules! words {
    ($(#[$doc:meta])* $name:ident { $($(#[$d:meta])* $case:ident = $word:literal),* $(,)? }) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(rename_all = "lowercase")]
        pub enum $name { $($(#[$d])* $case),* }

        impl $name {
            pub const WORDS: &[&str] = &[$($word),*];

            pub fn named(word: &str) -> Option<Self> {
                match word.trim().to_lowercase().as_str() {
                    $($word => Some(Self::$case),)*
                    _ => None,
                }
            }
        }
    };
}

words! {
    /// How a column shows its values besides writing them.
    Show {
        /// A bar behind each number, as long as the number is large.
        Bars = "bars",
        /// A darker cell for a larger number.
        Heat = "heat",
        /// Numbers below zero in red and above it in green.
        Signs = "signs",
        /// Each text in a rounded label of its own colour.
        Badges = "badges",
        /// The names of other files, by their titles, which a press opens.
        Links = "links",
    }
}

words! {
    ChartKind {
        /// Lying bars, for comparing things with names.
        Bars = "bars",
        /// Standing bars, for periods.
        Columns = "columns",
        Line = "line",
        /// Shares of a whole.
        Donut = "donut",
        /// A dot for each row: its first value across and its second up.
        Scatter = "scatter",
    }
}

words! {
    /// Where a cell has a line drawn along it.
    Line {
        Above = "above",
        Below = "below",
        Both = "both",
        Box = "box",
    }
}

/// A figure above the table.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Card {
    pub label: String,
    /// A formula, or text.
    pub value: String,
    /// A smaller line under it, also a formula or text.
    #[serde(skip_serializing_if = "is_default")]
    pub note: String,
    #[serde(skip_serializing_if = "is_default")]
    pub color: Option<Tint>,
    #[serde(skip_serializing_if = "is_default")]
    pub decimals: Option<u8>,
    #[serde(skip_serializing_if = "is_default")]
    pub percent: bool,
    /// Colours it red while a number is below zero and green above: `value` for its own, or a
    /// formula.
    #[serde(skip_serializing_if = "is_default")]
    pub signs: String,
    /// The file a press on it opens.
    #[serde(skip_serializing_if = "is_default")]
    pub link: String,
}

impl Card {
    /// Its colour, now that its numbers are known.
    pub fn tint(&self, sign: Option<f64>) -> Option<Tint> {
        match sign {
            Some(n) if n < 0.0 => Some(Tint::Red),
            Some(n) if n > 0.0 => Some(Tint::Green),
            _ => self.color,
        }
    }
}

/// Which cells a rule tests.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Reach {
    /// The data in a column.
    Column(u32),
    Cells(Rect),
}

/// How a cell looks while it passes a rule.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Wear {
    #[serde(skip_serializing_if = "is_default")]
    pub color: Option<Tint>,
    #[serde(skip_serializing_if = "is_default")]
    pub fill: Option<Tint>,
    #[serde(skip_serializing_if = "is_default")]
    pub solid: bool,
    #[serde(skip_serializing_if = "is_default")]
    pub bold: bool,
}

impl Wear {
    /// Takes from another rule what this one leaves open.
    pub fn over(self, under: Self) -> Self {
        Self {
            color: self.color.or(under.color),
            fill: self.fill.or(under.fill),
            solid: if self.fill.is_some() {
                self.solid
            } else {
                under.solid
            },
            bold: self.bold || under.bold,
        }
    }
}

/// A look that follows what cells hold.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rule {
    pub on: Reach,
    /// A test as filters have, such as `< 0`, or a formula written as for the first cell.
    pub when: String,
    /// Dresses the whole row rather than the cell.
    #[serde(default)]
    pub row: bool,
    #[serde(flatten)]
    pub wear: Wear,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Chart {
    pub title: String,
    pub kind: ChartKind,
    /// Formulas giving the names and the numbers: a column's heading, `=A2:A9` or a `FILTER`.
    pub labels: String,
    pub values: Vec<String>,
    /// What each of several values is called. Default: the formula as written.
    #[serde(default, skip_serializing_if = "is_default")]
    pub names: Vec<String>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub colors: Vec<Tint>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ColumnLook {
    /// What the heading says instead of the column's name.
    pub title: Option<String>,
    pub show: Option<Show>,
    pub color: Option<Tint>,
    pub badges: BTreeMap<String, Tint>,
    /// Long text goes on under itself, and the row grows.
    pub wrap: bool,
    /// What there is to pick from.
    pub choices: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    pub title: String,
    pub note: String,
    /// The colour of the headings, and a paler one of the bands and bars.
    pub accent: Option<Tint>,
    /// Every other row on a band.
    pub stripes: bool,
    /// No lines between cells.
    pub bare: bool,
    pub cards: Vec<Card>,
    pub charts: Vec<Chart>,
    pub columns: BTreeMap<u32, ColumnLook>,
    /// The first to say something about a cell wins.
    pub rules: Vec<Rule>,
}

impl Look {
    pub fn is_plain(&self) -> bool {
        *self == Self::default()
    }

    /// Whether anything goes above the cells.
    pub fn has_top(&self) -> bool {
        !(self.title.is_empty()
            && self.note.is_empty()
            && self.cards.is_empty()
            && self.charts.is_empty())
    }

    /// Runs over every formula it holds.
    pub fn formulas(&mut self, mut f: impl FnMut(&mut String)) {
        for c in &mut self.cards {
            f(&mut c.value);
            f(&mut c.note);
            f(&mut c.signs);
        }
        for c in &mut self.charts {
            f(&mut c.labels);
            c.values.iter_mut().for_each(&mut f);
        }
        for r in &mut self.rules {
            if is_formula(&r.when) {
                f(&mut r.when);
            }
        }
    }

    /// Follows the cells it reads and the columns it dresses.
    pub fn splice(&mut self, edit: Splice) {
        self.formulas(|f| {
            if f.starts_with('=') {
                *f = splice_input(f, edit);
            }
        });
        if edit.cols {
            self.columns = std::mem::take(&mut self.columns)
                .into_iter()
                .filter_map(|(c, k)| Some((edit.moved(c)?, k)))
                .collect();
        }
        self.rules.retain_mut(|r| {
            let to = match r.on {
                Reach::Column(c) if edit.cols => edit.moved(c).map(Reach::Column),
                Reach::Column(c) => Some(Reach::Column(c)),
                Reach::Cells(a) => (edit.moved_pos(a.min).zip(edit.moved_pos(a.max)))
                    .map(|(a, b)| Reach::Cells(Rect::new(a, b))),
            };
            to.is_some_and(|to| {
                r.on = to;
                true
            })
        });
    }

    /// What there is to pick from in a column.
    pub fn choices(&self, col: u32) -> &[String] {
        self.columns.get(&col).map_or(&[], |c| &c.choices)
    }

    /// Whether a column's text goes on under itself.
    pub fn wraps(&self, col: u32) -> bool {
        self.columns.get(&col).is_some_and(|c| c.wrap)
    }

    pub fn column(&mut self, col: u32) -> &mut ColumnLook {
        self.columns.entry(col).or_default()
    }

    /// Drops what says nothing, so that looks alike are equal.
    pub fn tidy(&mut self) {
        self.columns.retain(|_, c| *c != ColumnLook::default());
    }
}

/// The colours badges take in turn when nobody chose one. Red would say that something is wrong.
pub const BADGES: [Tint; 7] = [
    Tint::Blue,
    Tint::Orange,
    Tint::Green,
    Tint::Purple,
    Tint::Teal,
    Tint::Pink,
    Tint::Yellow,
];

/// How much higher than usual a row with text this large is.
pub fn extra_height(size: u8) -> f32 {
    (f32::from(size) * 1.55 + 6.0 - 26.0).max(0.0).round()
}

/// A figure worked out.
#[derive(Clone, Debug, PartialEq)]
pub struct Figure {
    pub value: Value,
    pub format: Format,
}

impl Default for Figure {
    fn default() -> Self {
        Self {
            value: Value::Empty,
            format: Format::Auto,
        }
    }
}

impl Figure {
    /// As its card shows it. Large amounts don't need their cents.
    pub fn shown(&self, decimals: Option<u8>, percent: bool) -> String {
        let decimals = decimals.or(match self.value {
            Value::Money(n, _) if (n == 0.0 || n.abs() >= 100.0) && !percent => Some(0),
            Value::Num(_) if percent => Some(1),
            _ => None,
        });
        let format = if percent {
            Format::Percent
        } else {
            self.format
        };
        value::display(&self.value, format, decimals)
    }
}

/// A chart's numbers, one list for each of its values.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plot {
    pub labels: Vec<String>,
    /// Where the labels fall when they are dates, otherwise empty.
    pub at: Vec<f64>,
    pub values: Vec<Vec<f64>>,
    /// Writes a number as the cells it came from do.
    pub like: Vec<Figure>,
    /// Why there is nothing to draw.
    pub error: Option<String>,
}

impl Plot {
    /// Whether it holds nothing but blanks and zeros.
    pub fn is_empty(&self) -> bool {
        (self.values.iter().flatten()).all(|n| *n == 0.0 || n.is_nan())
    }
}

/// What a card says.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shown {
    pub value: Figure,
    pub note: Figure,
    /// The number whose sign colours it.
    pub sign: Option<f64>,
}

/// Whether a rule's test is a formula. `= late`, with a space, is a value to look for.
pub fn is_formula(when: &str) -> bool {
    when.starts_with('=') && !when.starts_with("= ")
}

/// Everything above the cells, worked out.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Top {
    pub cards: Vec<Shown>,
    pub plots: Vec<Plot>,
    /// The smallest and largest number in each column that draws them.
    pub scales: BTreeMap<u32, (f64, f64)>,
    /// The colour of each text in columns of badges, in lower case.
    pub badges: BTreeMap<u32, BTreeMap<String, Tint>>,
    /// How much higher than usual some rows are.
    pub tall: BTreeMap<u32, f32>,
    /// What rules dress now: whole rows, and single cells.
    pub rows: BTreeMap<u32, Wear>,
    pub cells: BTreeMap<Pos, Wear>,
    /// What went wrong in each rule's formula.
    pub wrong: Vec<Option<ErrorKind>>,
}

impl Top {
    pub fn wear(&self, p: Pos) -> Wear {
        let row = self.rows.get(&p.row).copied().unwrap_or_default();
        self.cells.get(&p).map_or(row, |c| c.over(row))
    }
}
