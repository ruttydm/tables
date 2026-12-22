//! How a whole table looks: a title, figures and charts above it, bands of colour, and columns
//! that draw their numbers as bars. None of it changes what the cells hold.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::parse::splice_input;
use super::refs::Splice;
use super::sheet::Tint;
use super::value::{self, Format, Value};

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
        }
        for c in &mut self.charts {
            f(&mut c.labels);
            c.values.iter_mut().for_each(&mut f);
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

/// Everything above the cells, worked out.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Top {
    pub cards: Vec<(Figure, Figure)>,
    pub plots: Vec<Plot>,
    /// The smallest and largest number in each column that draws them.
    pub scales: BTreeMap<u32, (f64, f64)>,
    /// The colour of each text in columns of badges, in lower case.
    pub badges: BTreeMap<u32, BTreeMap<String, Tint>>,
    /// How much higher than usual some rows are.
    pub tall: BTreeMap<u32, f32>,
}
