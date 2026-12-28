//! A sheet's contents, and the edits people make to them.
//!
//! `Sheet` is cheap to clone: its cells sit behind an `Rc` that an edit copies on first write, so
//! undo keeps whole sheets instead of inverse operations.

use std::cell::Cell as StdCell;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use serde::{Deserialize, Serialize};

use super::date;
use super::eval::{Computed, Env, Grid, Names, Values, World};
use super::filter::Filter;
use super::fx::Rate;
use super::locale;
use super::look::{self, ChartKind, Figure, Line, Look, Plot, Reach, Rule, Show, Shown, Top, Wear};
use super::money::Cur;
use super::parse::{self, Expr};
use super::refs::{Hidden, MAX_COLS, MAX_ROWS, Pos, Rect, Splice};
use super::schema::{Column, Money};
use super::tailwind::{HUES, STEPS};
use super::value::{self, ErrorKind, Format, Value};

/// A cell's colour, saved by name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum Tint {
    // Palette entries rather than fixed colours, so a table reads well in light and dark. As a
    // fill, each is the Light one of its shades, which keeps the names tables saved before shades.
    Gray,
    Red,
    Orange,
    Yellow,
    Green,
    Teal,
    Blue,
    Purple,
    Pink,
    /// The theme's own colour. Only files and commands give it.
    Accent,
    /// A fill of one of [`Tint::ALL`] at another of its [`SHADES`]. Never the Light one, which is
    /// the plain colour.
    Shade {
        color: u8,
        shade: u8,
    },
    // Fixed colours, the same in light and dark. Tables saved before the shades can hold these,
    // but the menus no longer offer them.
    Black,
    White,
    /// A Tailwind colour, by its place in [`HUES`] and [`STEPS`].
    Tailwind {
        hue: u8,
        step: u8,
    },
}

/// The shades a fill comes in, lightest first.
pub const SHADES: [&str; 4] = ["Pale", "Light", "Medium", "Deep"];
const LIGHT: u8 = 1;

impl Tint {
    /// Where the plain colours sit among [`SHADES`], and green among [`Tint::ALL`].
    pub const LIGHT: u8 = LIGHT;
    pub const GREEN: u8 = 4;

    /// The colour a shade is of.
    pub fn plain(self) -> Self {
        match self {
            Self::Shade { color, .. } => Self::ALL[color as usize],
            t => t,
        }
    }

    /// A colour by its name, however it's written.
    pub fn named(word: &str) -> Option<Self> {
        Self::try_from(word.trim().to_string()).ok()
    }

    /// The ones that suit both light and dark.
    pub const ALL: [Self; 9] = [
        Self::Gray,
        Self::Red,
        Self::Orange,
        Self::Yellow,
        Self::Green,
        Self::Teal,
        Self::Blue,
        Self::Purple,
        Self::Pink,
    ];

    /// One of [`Tint::ALL`], by its place there, at one of [`SHADES`].
    pub fn shaded(color: u8, shade: u8) -> Self {
        if shade == LIGHT {
            Self::ALL[color as usize]
        } else {
            Self::Shade { color, shade }
        }
    }

    /// The fill menu, a shade at a time across the colours. No fill (`None`) heads the gray
    /// column, which moves down a shade for it: its grays are the lightest of all.
    pub fn fills() -> impl Iterator<Item = Option<Self>> {
        (0..SHADES.len() as u8).flat_map(|shade| {
            (0..Self::ALL.len() as u8).map(move |color| match (color, shade) {
                (0, 0) => None,
                (0, _) => Some(Self::shaded(0, shade - 1)),
                _ => Some(Self::shaded(color, shade)),
            })
        })
    }

    /// Where a palette entry sits among [`Tint::ALL`] and [`SHADES`].
    pub fn place(self) -> Option<(u8, u8)> {
        match self {
            Self::Shade { color, shade } => Some((color, shade)),
            t => Self::ALL
                .iter()
                .position(|&c| c == t)
                .map(|i| (i as u8, LIGHT)),
        }
    }

    pub fn name(self) -> String {
        match self {
            Self::Shade { color, shade } => {
                format!("{} {:?}", SHADES[shade as usize], Self::ALL[color as usize])
            }
            Self::Tailwind { hue, step } => {
                format!("{} {}", HUES[hue as usize].0, STEPS[step as usize])
            }
            named => format!("{named:?}"),
        }
    }

    /// The name a fill goes by in the menu, which gives the Light shade too.
    pub fn fill_name(self) -> String {
        match self.place() {
            Some((_, LIGHT)) => format!("Light {self:?}"),
            _ => self.name(),
        }
    }

    /// The sRGB of a colour that is the same in light and dark.
    pub fn fixed(self) -> Option<u32> {
        match self {
            Self::Black => Some(0x00_0000),
            Self::White => Some(0xFF_FFFF),
            Self::Tailwind { hue, step } => Some(HUES[hue as usize].1[step as usize]),
            _ => None,
        }
    }
}

impl From<Tint> for String {
    fn from(t: Tint) -> Self {
        t.name().to_lowercase()
    }
}

impl TryFrom<String> for Tint {
    type Error = String;

    /// Reads a name such as `Green` or `Deep Green`, or a Tailwind class's ending such as
    /// `sky-400`.
    fn try_from(s: String) -> Result<Self, String> {
        let place = |i: Option<usize>| i.map(|i| i as u8);
        let color = |s: &str| {
            place(
                Self::ALL
                    .iter()
                    .position(|c| c.name().eq_ignore_ascii_case(s)),
            )
        };
        let found = if let Some((first, second)) = s.split_once([' ', '-']) {
            let shade = place(SHADES.iter().position(|n| n.eq_ignore_ascii_case(first)));
            let tailwind = || {
                let hue = place(HUES.iter().position(|h| h.0.eq_ignore_ascii_case(first)));
                let step = place(STEPS.iter().position(|n| second.parse() == Ok(*n)));
                hue.zip(step)
                    .map(|(hue, step)| Self::Tailwind { hue, step })
            };
            (shade
                .zip(color(second))
                .map(|(shade, color)| Self::shaded(color, shade)))
            .or_else(tailwind)
        } else {
            (Self::ALL.into_iter())
                .chain([Self::Accent, Self::Black, Self::White])
                .find(|t| t.name().eq_ignore_ascii_case(&s))
        };
        found.ok_or_else(|| format!("{s:?} isn’t a color. Use one like Green or Deep Blue."))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HAlign {
    #[serde(alias = "left")]
    Left,
    #[serde(alias = "center")]
    Center,
    #[serde(alias = "right")]
    Right,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Style {
    #[serde(skip_serializing_if = "is_default")]
    pub bold: bool,
    #[serde(skip_serializing_if = "is_default")]
    pub italic: bool,
    #[serde(skip_serializing_if = "is_default")]
    pub align: Option<HAlign>,
    #[serde(skip_serializing_if = "is_default")]
    pub color: Option<Tint>,
    #[serde(skip_serializing_if = "is_default")]
    pub fill: Option<Tint>,
    #[serde(skip_serializing_if = "is_default")]
    pub format: Format,
    #[serde(skip_serializing_if = "is_default")]
    pub decimals: Option<u8>,
    /// What `Currency` means for a cell that doesn't name its own.
    #[serde(skip_serializing_if = "is_default")]
    pub currency: Option<Cur>,
    /// The size of its text, when it isn't the usual one.
    #[serde(skip_serializing_if = "is_default")]
    pub size: Option<u8>,
    /// The fill at full strength, with text that reads on it.
    #[serde(skip_serializing_if = "is_default")]
    pub solid: bool,
    #[serde(skip_serializing_if = "is_default")]
    pub line: Option<Line>,
}

fn is_default<T: Default + PartialEq>(v: &T) -> bool {
    *v == T::default()
}

#[derive(Clone, Debug, PartialEq)]
pub struct Cell {
    pub input: Rc<str>,
    pub style: Style,
}

impl Default for Cell {
    fn default() -> Self {
        Self {
            input: "".into(),
            style: Style::default(),
        }
    }
}

impl Cell {
    fn is_blank(&self) -> bool {
        self.input.is_empty() && self.style == Style::default()
    }

    pub fn is_formula(&self) -> bool {
        self.style.format != Format::Text && self.input.len() > 1 && self.input.starts_with('=')
    }
}

pub const DEFAULT_COL_WIDTH: f32 = 104.0;
const START_COLS: u32 = 26;
const START_ROWS: u32 = 200;

#[derive(Clone, Debug, PartialEq)]
pub struct Sheet {
    cells: Rc<BTreeMap<Pos, Cell>>,
    widths: Rc<BTreeMap<u32, f32>>,
    /// The first row stays in view while the rest scrolls, and sorting leaves it alone.
    pub header: bool,
    /// How many of the first columns stay in view.
    pub freeze: u32,
    /// Tests that hide the rows failing them.
    pub filters: Rc<BTreeMap<u32, Filter>>,
    /// What each column holds, for a data file.
    pub columns: Rc<BTreeMap<u32, Column>>,
    /// Widths that fit what a file holds, until a person picks their own.
    pub fitted: Rc<BTreeMap<u32, f32>>,
    /// The columns and rows of the data file the sheet shows, headings included. Cells past them
    /// are the person's own: totals, notes and worked out columns.
    pub file: Option<(u32, u32)>,
    pub look: Rc<Look>,
    cols: u32,
    rows: u32,
}

impl Default for Sheet {
    fn default() -> Self {
        Self {
            cells: Rc::default(),
            widths: Rc::default(),
            header: false,
            freeze: 0,
            filters: Rc::default(),
            columns: Rc::default(),
            fitted: Rc::default(),
            file: None,
            look: Rc::default(),
            cols: START_COLS,
            rows: START_ROWS,
        }
    }
}

impl Sheet {
    pub fn with(cells: BTreeMap<Pos, Cell>) -> Self {
        let mut s = Self {
            cells: Rc::new(cells),
            ..Self::default()
        };
        s.grow();
        s
    }

    pub fn cols(&self) -> u32 {
        self.cols
    }

    pub fn rows(&self) -> u32 {
        self.rows
    }

    pub fn cells(&self) -> &BTreeMap<Pos, Cell> {
        &self.cells
    }

    pub fn cell(&self, p: Pos) -> Option<&Cell> {
        self.cells.get(&p)
    }

    pub fn input(&self, p: Pos) -> &str {
        self.cells.get(&p).map_or("", |c| &c.input)
    }

    pub fn style(&self, p: Pos) -> Style {
        self.cells.get(&p).map_or_else(Style::default, |c| c.style)
    }

    /// A column's width, 0 when it's hidden.
    pub fn width(&self, col: u32) -> f32 {
        if self.columns.get(&col).is_some_and(|c| c.hidden) {
            return 0.0;
        }
        self.widths
            .get(&col)
            .or_else(|| self.fitted.get(&col))
            .copied()
            .unwrap_or(DEFAULT_COL_WIDTH)
    }

    pub fn is_hidden(&self, col: u32) -> bool {
        self.columns.get(&col).is_some_and(|c| c.hidden)
    }

    pub fn set_hidden(&mut self, col: u32, hidden: bool) {
        Rc::make_mut(&mut self.columns)
            .entry(col)
            .or_default()
            .hidden = hidden;
    }

    pub fn set_filter(&mut self, col: u32, filter: Option<Filter>) {
        let filters = Rc::make_mut(&mut self.filters);
        match filter {
            Some(f) => filters.insert(col, f),
            None => filters.remove(&col),
        };
    }

    /// One past the last column and row of the table itself: the file's data and what was typed
    /// right under or beside it, or the filled rows from the top. Totals beneath aren't part of it.
    pub fn data(&self) -> (u32, u32) {
        let row_kind = |row: u32, cols: u32| self.row_kind(row, cols);
        if let Some((mut cols, mut rows)) = self.file {
            while cols < MAX_COLS && self.adds_column(cols) {
                cols += 1;
            }
            while let (true, false) = row_kind(rows, cols) {
                rows += 1;
            }
            return (cols, rows);
        }
        let (cols, used) = self.used();
        let mut rows = u32::from(self.header);
        while rows < used && row_kind(rows, cols).0 {
            rows += 1;
        }
        while rows > 1 && (0..cols).any(|c| self.is_total(Pos::new(c, rows - 1))) {
            rows -= 1;
        }
        (cols, rows)
    }

    /// Whether a row has anything in it, and whether it has a formula of its own: one that isn't
    /// the formula above carried on.
    fn row_kind(&self, row: u32, cols: u32) -> (bool, bool) {
        let (mut filled, mut formula) = (false, false);
        for c in 0..cols {
            if let Some(cell) = self.cells.get(&Pos::new(c, row)) {
                filled |= !cell.input.is_empty();
                formula |= cell.is_formula() && !self.carries_on(Pos::new(c, row));
            }
        }
        (filled, formula)
    }

    /// Whether a cell has the formula of the one above it, moved down.
    fn carries_on(&self, p: Pos) -> bool {
        let Some(above) = p.row.checked_sub(1).map(|r| Pos::new(p.col, r)) else {
            return false;
        };
        match (self.cells.get(&above), self.cells.get(&p)) {
            (Some(a), Some(b)) if a.is_formula() && b.is_formula() => {
                *b.input == *parse::shift_input(&a.input, 0, 1)
            }
            _ => false,
        }
    }

    /// Gives a new row at the end of the data the formulas of the row above, where they run down
    /// the whole column.
    fn complete_row(&mut self, row: u32) {
        let first = u32::from(self.header);
        for col in 0..self.used().0 {
            let p = Pos::new(col, row);
            let whole = row > first
                && self.cells.get(&p).is_none_or(|c| c.input.is_empty())
                && self
                    .cells
                    .get(&Pos::new(col, row - 1))
                    .is_some_and(Cell::is_formula)
                && (row - 1 == first || self.carries_on(Pos::new(col, row - 1)));
            if whole {
                let mut cell = self.cells[&Pos::new(col, row - 1)].clone();
                cell.input = parse::shift_input(&cell.input, 0, 1).into();
                self.put(p, cell);
            }
        }
    }

    /// Makes room for a row at the end of a data file, moving what is under it down.
    pub fn add_row(&mut self) -> u32 {
        let end = self.data().1;
        if self.used().1 > end {
            self.splice(Splice {
                cols: false,
                at: end,
                count: 1,
            });
        }
        end
    }

    /// Whether the column past a file's last one has a heading and no formulas: a new column of
    /// data rather than one worked out from the others.
    fn adds_column(&self, col: u32) -> bool {
        let heading = self.cells.get(&Pos::new(col, 0));
        heading.is_some_and(|c| !c.input.is_empty() && !c.is_formula())
            && !self
                .cells
                .range(Pos::new(col, 1)..Pos::new(col + 1, 0))
                .any(|(_, c)| c.is_formula())
    }

    /// Whether a cell is written to the data file as plain data.
    fn in_file(&self, p: Pos) -> bool {
        if self.file.is_none() {
            return false;
        }
        let (cols, rows) = self.data();
        p.col < cols && (p.row < rows || (p.row == rows && !self.row_kind(rows, cols).1))
    }

    /// The columns of dates in a data file.
    pub fn date_columns(&self) -> Vec<u32> {
        self.columns
            .iter()
            .filter(|(_, c)| matches!(c.format, Format::Date | Format::DateTime))
            .map(|(c, _)| *c)
            .collect()
    }

    /// The date an amount in a row is from: the only date column, or the one whose heading says
    /// it is about the transaction. `None` when that would be a guess.
    pub fn date_column(&self) -> Option<u32> {
        const BEST: [&str; 12] = [
            "date",
            "booking_date",
            "booked_at",
            "transaction_date",
            "trade_date",
            "payment_date",
            "paid_at",
            "invoice_date",
            "posted_at",
            "as_of",
            "value_date",
            "created_at",
        ];
        let all = self.date_columns();
        if let [only] = all[..] {
            return Some(only);
        }
        let name = |c: u32| {
            self.input(Pos::new(c, 0))
                .trim()
                .to_lowercase()
                .replace([' ', '-'], "_")
        };
        BEST.iter()
            .find_map(|b| all.iter().copied().find(|c| name(*c) == *b))
    }

    /// The currency a row names in a column.
    pub fn currency_at(&self, col: u32, row: u32) -> Option<Cur> {
        Cur::named(self.input(Pos::new(col, row)))
            .or_else(|| Cur::new(self.input(Pos::new(col, row))))
    }

    /// What a cell without a formula holds.
    pub fn literal(&self, p: Pos, cell: &Cell, end: (u32, u32)) -> Computed {
        let style = cell.style;
        let of_file = self.file.is_some() && p.col < end.0 && p.row < end.1;
        let (value, format) = if style.format == Format::Text || (of_file && p.row == 0) {
            (Value::text(cell.input.clone()), Format::Text)
        } else if of_file && let Some(column) = self.columns.get(&p.col) {
            column.read(&cell.input, |c| self.currency_at(c, p.row))
        } else {
            value::parse_literal(&cell.input)
        };
        let value = match value {
            Value::Num(n) if style.format == Format::Currency => Value::Money(
                n,
                style.currency.unwrap_or_else(|| locale::current().currency),
            ),
            v => v,
        };
        // Text a percentage was expected in isn't one.
        let format = match style.format {
            Format::Auto if of_file => format,
            f => f,
        };
        Computed { value, format }
    }

    /// How a formula's number shows: as its column does, when that was chosen or when the formula
    /// doesn't say. Rows under the data don't follow their column.
    fn result_format(&self, p: Pos, value: &Value, inferred: Format) -> Format {
        let of_data = self.file.is_some_and(|(_, rows)| p.row > 0 && p.row < rows);
        match self.columns.get(&p.col) {
            Some(c)
                if of_data
                    && matches!(value, Value::Num(_))
                    && matches!(
                        c.format,
                        Format::Number | Format::Percent | Format::Date | Format::DateTime
                    )
                    && (c.chosen || inferred == Format::Auto) =>
            {
                c.format
            }
            // `€5 * 1.20` is euros, however the 1.20 was dressed.
            _ if matches!(value, Value::Money(..)) && inferred == Format::Number => Format::Auto,
            _ => inferred,
        }
    }

    /// The currency a plain number is in, from a column that was told to hold it.
    fn result_currency(&self, p: Pos) -> Option<Cur> {
        self.file.filter(|(_, rows)| p.row > 0 && p.row < *rows)?;
        let c = (self.columns.get(&p.col)).filter(|c| c.chosen && c.format == Format::Currency)?;
        match c.money {
            Money::None => None,
            Money::Is(cur) => Some(cur),
            Money::From(col) => self.currency_at(col, p.row),
        }
    }

    pub fn widths(&self) -> &BTreeMap<u32, f32> {
        &self.widths
    }

    pub fn set_width(&mut self, col: u32, width: f32) {
        Rc::make_mut(&mut self.widths).insert(col, width.clamp(32.0, 800.0).round());
    }

    /// Goes back to the width that fits.
    pub fn reset_width(&mut self, col: u32) {
        Rc::make_mut(&mut self.widths).remove(&col);
    }

    /// One past the last column and row that hold anything.
    pub fn used(&self) -> (u32, u32) {
        let cols = self.cells.last_key_value().map_or(0, |(p, _)| p.col + 1);
        let rows = self.cells.keys().map(|p| p.row + 1).max().unwrap_or(0);
        (cols, rows)
    }

    /// Room to keep going past the last thing entered.
    fn grow(&mut self) {
        let (cols, rows) = self.used();
        self.cols = self.cols.max(cols + 4).min(MAX_COLS);
        self.rows = self.rows.max(rows + 50).min(MAX_ROWS);
    }

    pub fn put(&mut self, p: Pos, cell: Cell) {
        if p.col >= MAX_COLS || p.row >= MAX_ROWS {
            return;
        }
        let cells = Rc::make_mut(&mut self.cells);
        if cell.is_blank() {
            cells.remove(&p);
        } else {
            cells.insert(p, cell);
        }
        if p.col + 1 >= self.cols || p.row + 1 >= self.rows {
            self.grow();
        }
    }

    /// `3200` as `3200.00`, in a column that writes every amount with two decimals.
    fn with_places(&self, p: Pos, text: String) -> String {
        let point = match self.columns.get(&p.col).map(|c| c.digits) {
            Some(super::schema::Digits::Points) => ',',
            _ => '.',
        };
        let places = |s: &str| -> Option<usize> {
            let digits = s.strip_prefix('-').unwrap_or(s);
            let (whole, frac) = digits.split_once(point).unwrap_or((digits, ""));
            let all = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
            (!whole.is_empty() && all(whole) && all(frac)).then_some(frac.len())
        };
        let Some(own) = places(&text) else {
            return text;
        };
        let end = self.data().1;
        let mut others = self
            .cells
            .range(Pos::new(p.col, u32::from(self.header))..Pos::new(p.col, end))
            .filter(|(q, c)| **q != p && !c.input.is_empty() && !c.is_formula())
            .map(|(_, c)| places(c.input.trim()));
        let Some(Some(n)) = others.next() else {
            return text;
        };
        if n <= own || !others.all(|o| o == Some(n)) {
            return text;
        }
        let sep = if own == 0 {
            point.to_string()
        } else {
            String::new()
        };
        format!("{text}{sep}{}", "0".repeat(n - own))
    }

    /// Enters text into a data file, written the way its column is. An amount in another
    /// currency changes what the row's currency column says.
    fn enter_in_file(&mut self, p: Pos, input: &str) {
        let mut cell = self.cells.get(&p).cloned().unwrap_or_default();
        cell.style.format = match cell.style.format {
            Format::Text => Format::Auto,
            f => f,
        };
        let input = input.strip_prefix('\'').unwrap_or(input);
        let column = self.columns.get(&p.col).copied().unwrap_or_default();
        let mut text = input.to_string();
        if p.row > 0 && column.format != Format::Text {
            if let (Some((neg, cur, digits)), Value::Money(..)) = (
                value::split_amount(input.trim()),
                value::parse_literal(input).0,
            ) {
                let digits = format!("{}{digits}", if neg { "-" } else { "" });
                match column.money {
                    Money::Is(c) if c == cur => text = column.write(&digits),
                    Money::From(from) => {
                        text = column.write(&digits);
                        let at = Pos::new(from, p.row);
                        if self.currency_at(from, p.row) != Some(cur) {
                            let mut code = self.cells.get(&at).cloned().unwrap_or_default();
                            code.input = cur.code().into();
                            self.put(at, code);
                        }
                    }
                    _ => {}
                }
            } else {
                text = column.write(input);
            }
            text = self.with_places(p, text);
        }
        if text.starts_with('=') {
            // Said to be text with a `'` in front.
            cell.style.format = Format::Text;
        }
        let total = ["total", "sum", "average", "totaal"]
            .iter()
            .any(|w| text.to_lowercase().starts_with(w));
        let new = p.row > 0 && p.row == self.data().1 && !text.is_empty() && !total;
        cell.input = text.into();
        self.put(p, cell);
        if new {
            self.complete_row(p.row);
        }
    }

    /// Enters text as if typed: `$5` and `10%` also set how the cell shows its number.
    pub fn enter(&mut self, p: Pos, input: &str) {
        if self.in_file(p) && !(input.len() > 1 && input.starts_with('=')) {
            return self.enter_in_file(p, input);
        }
        let mut cell = self.cells.get(&p).cloned().unwrap_or_default();
        let mut input = input.to_string();
        if cell.style.format != Format::Text && !input.starts_with('=') {
            let (value, format) = value::parse_literal(&input);
            if cell.style.format == Format::Percent
                && format == Format::Auto
                && matches!(value, Value::Num(_))
            {
                input.push('%');
            }
            // The number names its own currency now.
            if format == Format::Currency {
                cell.style.currency = value.currency();
            }
            if cell.style.format == Format::Auto
                || (format == Format::Date && cell.style.format != Format::Date)
            {
                cell.style.format = format;
            }
        }
        cell.input = input.into();
        self.put(p, cell);
    }

    /// Shows a block as amounts in a currency. Amounts typed in another one become this one:
    /// it says what they are, and converts nothing.
    pub fn set_currency(&mut self, r: Rect, cur: Cur) {
        let r = self.trim(r);
        if let Some((_, rows)) = self.file
            && r.min.row <= 1
            && r.max.row + 1 >= rows
        {
            for col in r.min.col..=r.max.col {
                let c = Rc::make_mut(&mut self.columns).entry(col).or_default();
                (c.format, c.money, c.chosen) = (Format::Currency, Money::Is(cur), true);
            }
            return;
        }
        for p in r.iter() {
            let mut cell = self.cells.get(&p).cloned().unwrap_or_default();
            if !cell.is_formula()
                && !self.in_file(p)
                && let Some((neg, _, digits)) = value::split_amount(cell.input.trim())
            {
                cell.input = format!("{}{digits}", if neg { "-" } else { "" }).into();
            }
            cell.style.format = Format::Currency;
            cell.style.currency = Some(cur);
            self.put(p, cell);
        }
    }

    /// Changes how whole columns of a data file show, or `false` when `r` isn't whole columns.
    pub fn set_columns(&mut self, r: Rect, f: impl Fn(&mut Column)) -> bool {
        let t = self.trim(r);
        let whole = self
            .file
            .is_some_and(|(_, rows)| t.min.row <= 1 && t.max.row + 1 >= rows && rows > 1);
        if whole {
            for col in t.min.col..=t.max.col {
                let c = Rc::make_mut(&mut self.columns).entry(col).or_default();
                f(c);
                c.chosen = true;
            }
        }
        whole
    }

    pub fn clear(&mut self, r: Rect) {
        for p in self.filled(r) {
            let cell = Cell {
                input: "".into(),
                style: self.style(p),
            };
            self.put(p, cell);
        }
    }

    /// Positions in a rect that hold a cell.
    pub fn filled(&self, r: Rect) -> Vec<Pos> {
        (r.min.col..=r.max.col)
            .flat_map(|c| {
                self.cells
                    .range(Pos::new(c, r.min.row)..=Pos::new(c, r.max.row))
                    .map(|(p, _)| *p)
            })
            .collect()
    }

    /// Changes the style of every cell in a rect. A rect running to the sheet's edge stops at the
    /// part in use, so colouring a column doesn't create a cell in every row.
    pub fn restyle(&mut self, r: Rect, f: impl Fn(&mut Style)) {
        for p in self.trim(r).iter() {
            let mut cell = self.cells.get(&p).cloned().unwrap_or_default();
            f(&mut cell.style);
            self.put(p, cell);
        }
    }

    /// Whole-column and whole-row selections cut to the part in use.
    pub fn trim(&self, r: Rect) -> Rect {
        let (cols, rows) = self.used();
        let mut r = r;
        if r.min.row == 0 && r.max.row + 1 >= self.rows {
            r.max.row = rows.max(1) - 1;
        }
        if r.min.col == 0 && r.max.col + 1 >= self.cols {
            r.max.col = cols.max(1) - 1;
        }
        r
    }

    /// Inserts or deletes whole rows or columns, and every formula follows the cells it named.
    pub fn splice(&mut self, edit: Splice) {
        let old = std::mem::take(Rc::make_mut(&mut self.cells));
        let cells = old
            .into_iter()
            .filter_map(|(p, mut c)| {
                let p = edit.moved_pos(p)?;
                if c.is_formula() {
                    c.input = parse::splice_input(&c.input, edit).into();
                }
                (p.col < MAX_COLS && p.row < MAX_ROWS).then_some((p, c))
            })
            .collect();
        self.cells = Rc::new(cells);
        if *self.look != Look::default() {
            Rc::make_mut(&mut self.look).splice(edit);
        }
        if let Some((cols, rows)) = &mut self.file {
            let n = if edit.cols { cols } else { rows };
            if edit.at < *n {
                // Cells inserted inside the data join it; deleted ones leave.
                *n = if edit.count >= 0 {
                    (i64::from(*n) + edit.count) as u32
                } else {
                    let gone = (-edit.count).min(i64::from(*n - edit.at));
                    *n - gone as u32
                };
            }
        }
        if edit.cols {
            let moved = |m: &BTreeMap<u32, Column>| -> BTreeMap<u32, Column> {
                m.iter()
                    .filter_map(|(c, k)| {
                        let mut k = *k;
                        if let Money::From(from) = k.money {
                            k.money = edit.moved(from).map_or(Money::None, Money::From);
                        }
                        Some((edit.moved(*c)?, k))
                    })
                    .collect()
            };
            self.columns = Rc::new(moved(&self.columns));
            self.filters = Rc::new(
                self.filters
                    .iter()
                    .filter_map(|(c, f)| Some((edit.moved(*c)?, f.clone())))
                    .collect(),
            );
            self.fitted = Rc::new(
                self.fitted
                    .iter()
                    .filter_map(|(c, w)| Some((edit.moved(*c)?, *w)))
                    .collect(),
            );
            if edit.at < self.freeze {
                let n = i64::from(self.freeze) + edit.count;
                self.freeze = n.max(i64::from(edit.at)) as u32;
            }
            self.widths = Rc::new(
                self.widths
                    .iter()
                    .filter_map(|(c, w)| Some((edit.moved(*c)?, *w)))
                    .collect(),
            );
        }
        let resize = |n: u32, min: u32, max: u32| {
            (i64::from(n) + edit.count).clamp(i64::from(min), i64::from(max)) as u32
        };
        if edit.cols {
            self.cols = resize(self.cols, START_COLS, MAX_COLS);
        } else {
            self.rows = resize(self.rows, START_ROWS, MAX_ROWS);
        }
        self.grow();
    }

    /// Whether a cell's formula reads down several rows.
    fn is_total(&self, p: Pos) -> bool {
        parse::references(self.input(p))
            .iter()
            .any(|(r, _)| r.rect().rows() > 1)
    }

    /// The part of a selection a sort reorders: its filled rows, without the header or a total
    /// that closes them.
    pub fn sort_within(&self, r: Rect) -> Option<Rect> {
        let mut r = self.trim(r);
        if self.header && r.min.row == 0 {
            r.min.row = 1;
        }
        let filled = self.filled(r);
        r.max.row = (filled.iter().filter(|p| !self.input(**p).is_empty()))
            .map(|p| p.row)
            .max()?;
        // In a column of running totals the row above has one too, and those rows do sort.
        let closes = |col: u32| {
            r.max.row > r.min.row
                && self.is_total(Pos::new(col, r.max.row))
                && !self.is_total(Pos::new(col, r.max.row - 1))
        };
        if (r.min.col..=r.max.col).any(closes) {
            r.max.row -= 1;
        }
        (r.max.row > r.min.row).then_some(r)
    }

    /// The rows a sort by `at`'s column would reorder: the run of filled cells around it, leaving
    /// out the header and any total beneath.
    pub fn sort_region(&self, at: Pos) -> Option<Rect> {
        let first = u32::from(self.header);
        let sortable = |row: u32| {
            let p = Pos::new(at.col, row);
            !self.input(p).is_empty() && !self.is_total(p)
        };
        if self.file.is_some() {
            // A gap in one column doesn't end a data file.
            let rows = self.data().1;
            let cols = self.used().0;
            return (at.row >= first && at.row < rows && rows > first + 1)
                .then(|| Rect::new(Pos::new(0, first), Pos::new(cols - 1, rows - 1)));
        }
        if at.row < first || !sortable(at.row) {
            return None;
        }
        let mut lo = at.row;
        while lo > first && sortable(lo - 1) {
            lo -= 1;
        }
        let mut hi = at.row;
        while sortable(hi + 1) {
            hi += 1;
        }
        let cols = self.used().0;
        (hi > lo).then(|| Rect::new(Pos::new(0, lo), Pos::new(cols - 1, hi)))
    }

    /// Reorders the rows of `region` by one column. Empty cells always sort last.
    pub fn sort(&mut self, region: Rect, col: u32, descending: bool, values: &Values) {
        let key = |row: u32| {
            values
                .get(&Pos::new(col, row))
                .map_or(Value::Empty, |c| c.value.clone())
        };
        let mut order: Vec<(u32, Value)> = (region.min.row..=region.max.row)
            .map(|r| (r, key(r)))
            .collect();
        order.sort_by(|(_, a), (_, b)| {
            let empty = |v: &Value| *v == Value::Empty;
            empty(a).cmp(&empty(b)).then_with(|| {
                if descending {
                    b.compare(a)
                } else {
                    a.compare(b)
                }
            })
        });
        let old = self.cells.clone();
        for (i, (from, _)) in order.iter().enumerate() {
            let to = region.min.row + i as u32;
            for col in region.min.col..=region.max.col {
                let mut cell = old.get(&Pos::new(col, *from)).cloned().unwrap_or_default();
                if cell.is_formula() {
                    cell.input =
                        parse::shift_input(&cell.input, 0, i64::from(to) - i64::from(*from)).into();
                }
                self.put(Pos::new(col, to), cell);
            }
        }
    }

    /// Extends `src` over `dst` (which contains it) as dragging the fill handle does: formulas
    /// shift, sequences continue, and anything else repeats.
    pub fn fill(&mut self, src: Rect, dst: Rect) {
        let vertical = dst.min.col == src.min.col && dst.max.col == src.max.col;
        let lanes = if vertical {
            src.min.col..=src.max.col
        } else {
            src.min.row..=src.max.row
        };
        for lane in lanes {
            let at = |i: u32| {
                if vertical {
                    Pos::new(lane, i)
                } else {
                    Pos::new(i, lane)
                }
            };
            let span = |r: Rect| {
                if vertical {
                    (r.min.row, r.max.row)
                } else {
                    (r.min.col, r.max.col)
                }
            };
            let ((s0, s1), (d0, d1)) = (span(src), span(dst));
            let cells: Vec<Cell> = (s0..=s1)
                .map(|i| self.cells.get(&at(i)).cloned().unwrap_or_default())
                .collect();
            let series = Series::detect(&cells);
            let n = i64::from(s1 - s0 + 1);
            for i in (d0..=d1).filter(|i| !(s0..=s1).contains(i)) {
                let offset = i64::from(i) - i64::from(s0);
                let from = offset.rem_euclid(n);
                let mut cell = cells[from as usize].clone();
                if cell.is_formula() {
                    let d = offset - from;
                    let (dc, dr) = if vertical { (0, d) } else { (d, 0) };
                    cell.input = parse::shift_input(&cell.input, dc, dr).into();
                } else if let Some(s) = &series {
                    cell.input = s.at(offset, cell.style.format).into();
                }
                self.put(at(i), cell);
            }
        }
    }
}

/// A run the fill handle can continue.
enum Series {
    Numbers {
        start: f64,
        step: f64,
        cur: Option<Cur>,
    },
    /// `Week 1`, `Week 2`, …
    Numbered {
        prefix: String,
        start: i64,
        step: i64,
    },
    /// Month and weekday names, in the list and at the length typed.
    Names {
        list: &'static [&'static str],
        short: bool,
        start: i64,
        step: i64,
    },
}

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const WEEKDAYS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];

impl Series {
    fn detect(cells: &[Cell]) -> Option<Self> {
        if cells
            .iter()
            .any(|c| c.is_formula() || c.style.format == Format::Text)
        {
            return None;
        }
        let literals: Vec<(Value, Format)> = cells
            .iter()
            .map(|c| value::parse_literal(&c.input))
            .collect();
        let nums: Vec<f64> = literals.iter().filter_map(|(v, _)| v.number()).collect();
        if nums.len() == cells.len() {
            let start = nums[0];
            let cur = literals[0].0.currency();
            if literals.iter().any(|(v, _)| v.currency() != cur) {
                return None;
            }
            return match nums.len() {
                // One number repeats; one date counts on.
                1 => (literals[0].1 == Format::Date).then_some(Self::Numbers {
                    start,
                    step: 1.0,
                    cur,
                }),
                _ => {
                    let step = nums[1] - nums[0];
                    let even = nums
                        .windows(2)
                        .all(|w| (w[1] - w[0] - step).abs() < 1e-9 * step.abs().max(1.0));
                    even.then_some(Self::Numbers { start, step, cur })
                }
            };
        }
        let step_of = |ns: &[i64]| match ns {
            [_] => Some(1),
            [a, b, ..] if ns.windows(2).all(|w| w[1] - w[0] == b - a) => Some(b - a),
            _ => None,
        };
        for list in [&MONTHS[..], &WEEKDAYS[..]] {
            for short in [false, true] {
                let find = |c: &Cell| {
                    let i = list.iter().position(|n| {
                        c.input
                            .eq_ignore_ascii_case(if short { &n[..3] } else { n })
                    })?;
                    Some(i as i64)
                };
                if let Some(ns) = cells.iter().map(find).collect::<Option<Vec<_>>>()
                    && let Some(step) = step_of(&ns)
                {
                    return Some(Self::Names {
                        list,
                        short,
                        start: ns[0],
                        step,
                    });
                }
            }
        }
        let split = |c: &Cell| {
            let digits = c.input.bytes().rev().take_while(u8::is_ascii_digit).count();
            let (prefix, n) = c.input.split_at(c.input.len() - digits);
            (!prefix.is_empty() && (1..=9).contains(&digits))
                .then(|| Some((prefix.to_string(), n.parse().ok()?)))?
        };
        let parts: Vec<(String, i64)> = cells.iter().map(split).collect::<Option<_>>()?;
        let ns: Vec<i64> = parts.iter().map(|p| p.1).collect();
        let prefix = parts[0].0.clone();
        parts.iter().all(|p| p.0 == prefix).then_some(())?;
        Some(Self::Numbered {
            prefix,
            start: ns[0],
            step: step_of(&ns)?,
        })
    }

    fn at(&self, i: i64, format: Format) -> String {
        match self {
            Self::Numbers { start, step, cur } => {
                let n = start + step * i as f64;
                match format {
                    Format::Date | Format::DateTime => date::iso(n),
                    Format::Percent => format!("{}%", value::general(n * 100.0, 12)),
                    _ => {
                        let s = value::general(n, 12);
                        match cur {
                            Some(c) => value::typed(&format!("{c} {s}"), &locale::Locale::US),
                            None => s,
                        }
                    }
                }
            }
            Self::Numbered {
                prefix,
                start,
                step,
            } => format!("{prefix}{}", (start + step * i).max(0)),
            Self::Names {
                list,
                short,
                start,
                step,
            } => {
                let name = list[(start + step * i).rem_euclid(list.len() as i64) as usize];
                if *short {
                    name[..3].into()
                } else {
                    name.into()
                }
            }
        }
    }
}

/// Computes a sheet's values, keeping parsed formulas between runs.
#[derive(Default)]
pub struct Calc {
    values: Values,
    parsed: HashMap<Rc<str>, Rc<Formula>>,
    seed: StdCell<u64>,
    /// Exchange rates and other tables that formulas may read.
    pub world: World,
    /// The cells each formula giving a block fills, by the cell it's in.
    spills: BTreeMap<Pos, Rect>,
    /// Rows the filters hide.
    hidden: Hidden,
    /// The figures and charts above the cells, and what columns need to draw their numbers.
    pub top: Top,
}

struct Formula {
    expr: Expr,
    reads: Vec<Rect>,
    /// Columns read by heading, and whether only this row's cell.
    columns: Vec<(String, bool)>,
}

impl Formula {
    fn new(input: &str) -> Self {
        let expr = parse::parse(&input[1..]).unwrap_or_else(Expr::Err);
        let mut reads = Vec::new();
        expr.each_ref(&mut |r| reads.push(r.rect()));
        let mut columns = Vec::new();
        expr.each_column(&mut |name, this| columns.push((name.to_string(), this)));
        Self {
            expr,
            reads,
            columns,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Mark {
    Open,
    Done,
}

impl Calc {
    pub fn values(&self) -> &Values {
        &self.values
    }

    pub fn value(&self, p: Pos) -> Value {
        self.values
            .get(&p)
            .map_or(Value::Empty, |c| c.value.clone())
    }

    /// The format a formula takes over from a cell.
    pub fn passes_on(&self, p: Pos) -> Format {
        (self.values.get(&p)).map_or(Format::Auto, Computed::passes_on)
    }

    /// Rows the filters hide.
    pub fn hidden(&self) -> &Hidden {
        &self.hidden
    }

    /// Leaves other rows out of view than the filters do, until the next run.
    pub fn hide(&mut self, rows: Hidden) {
        self.hidden = rows;
    }

    /// The block a cell's formula fills, for one that gives more than a value.
    pub fn spill(&self, p: Pos) -> Option<Rect> {
        self.spills.get(&p).copied()
    }

    /// The formula a cell's value came from, when that is in another cell.
    pub fn spilled_from(&self, p: Pos) -> Option<Pos> {
        self.spills
            .iter()
            .find(|(from, r)| **from != p && r.contains(p))
            .map(|(from, _)| *from)
    }

    /// One past the last column and row holding anything, results included.
    pub fn extent(&self, sheet: &Sheet) -> (u32, u32) {
        let (mut cols, mut rows) = sheet.used();
        for r in self.spills.values() {
            cols = cols.max(r.max.col + 1);
            rows = rows.max(r.max.row + 1);
        }
        (cols, rows)
    }

    /// Recomputes everything. `now` is the local date and time as a serial.
    pub fn run(&mut self, sheet: &Sheet, now: f64) {
        self.seed.set(
            self.seed
                .get()
                .wrapping_add(now.to_bits())
                .wrapping_mul(0x9E37_79B9_7F4A_7C15)
                | 1,
        );
        let end = sheet.data();
        let names = Names::of(sheet);
        let mut formulas: BTreeMap<Pos, Rc<Formula>> = BTreeMap::new();
        let mut parsed = HashMap::with_capacity(self.parsed.len());
        let mut literals = Values::new();
        for (p, cell) in sheet.cells() {
            if cell.is_formula() {
                let f = parsed.entry(cell.input.clone()).or_insert_with(|| {
                    self.parsed
                        .get(&cell.input)
                        .cloned()
                        .unwrap_or_else(|| Rc::new(Formula::new(&cell.input)))
                });
                formulas.insert(*p, f.clone());
            } else if !cell.input.is_empty() {
                literals.insert(*p, sheet.literal(*p, cell, end));
            }
        }
        self.parsed = parsed;
        self.hidden = hidden_rows(sheet, &literals, &formulas, end);

        // How large a block a formula gives isn't known until it has run, and others may read it.
        // So once blocks appear or change size, everything runs again knowing where they are.
        self.spills.clear();
        let seed = self.seed.get();
        for _ in 0..5 {
            self.seed.set(seed);
            self.values = literals.clone();
            let before = std::mem::take(&mut self.spills);
            self.pass(sheet, now, &formulas, &names, &before);
            let hidden = hidden_rows(sheet, &self.values, &BTreeMap::new(), end);
            let settled = self.spills == before && hidden == self.hidden;
            self.hidden = hidden;
            if settled {
                break;
            }
        }
        self.top = self.top_of(sheet, now, &names, end);
    }

    /// Works out what the table's look asks for, now that its cells are known.
    fn top_of(&self, sheet: &Sheet, now: f64, names: &Names, end: (u32, u32)) -> Top {
        let mut top = Top {
            tall: sheet
                .cells
                .iter()
                .filter_map(|(p, c)| Some((p.row, look::extra_height(c.style.size?))))
                .filter(|(_, h)| *h > 0.0)
                .fold(BTreeMap::new(), |mut all, (row, h)| {
                    let most = all.entry(row).or_insert(h);
                    *most = f32::max(*most, h);
                    all
                }),
            ..Top::default()
        };
        let looks = &sheet.look;
        if **looks == Look::default() {
            return top;
        }
        let locals = Default::default();
        let used = sheet.used();
        let env = Env {
            values: &self.values,
            used,
            at: Pos::new(used.0.min(MAX_COLS - 1), 0),
            now,
            seed: &self.seed,
            names,
            world: &self.world,
            hidden: &self.hidden,
            locals: &locals,
        };
        // Every value a formula gives, and the format of the first.
        let all = |input: &str| -> (Vec<Value>, Format) {
            let f = Formula::new(input);
            let result = env.arg(&f.expr);
            let values = match env.block(&result).map(|a| a.grid(&env)) {
                Some(Ok(g)) => g.cells.clone(),
                Some(Err(e)) => vec![Value::Err(e)],
                None => vec![env.scalar(&result)],
            };
            (values, env.format_of(&f.expr))
        };
        let figure = |input: &str| -> Figure {
            if !input.starts_with('=') {
                let (value, format) = (Value::text(input), Format::Text);
                return Figure { value, format };
            }
            let (mut values, format) = all(input);
            let value = values.drain(..).next().unwrap_or(Value::Empty);
            let format = match (&value, format) {
                (Value::Money(..), Format::Number) => Format::Auto,
                (_, f) => f,
            };
            Figure { value, format }
        };
        top.cards = looks
            .cards
            .iter()
            .map(|c| {
                let value = figure(&c.value);
                let sign = match c.signs.as_str() {
                    "" => None,
                    "value" => value.value.number(),
                    f => figure(f).value.number(),
                };
                let note = figure(&c.note);
                Shown { value, note, sign }
            })
            .collect();
        top.plots = looks
            .charts
            .iter()
            .map(|c| {
                // A heading stands for its column, as far as it's in view.
                let list = |s: &str| match names.find(s) {
                    Some(col) if !s.starts_with('=') => {
                        let cells = (u32::from(sheet.header)..end.1)
                            .filter(|r| !self.hidden.contains(*r))
                            .map(|r| self.values.get(&Pos::new(col, r)));
                        let values: Vec<Value> = cells
                            .map(|c| c.map_or(Value::Empty, |c| c.value.clone()))
                            .collect();
                        let first = Pos::new(col, u32::from(sheet.header));
                        let format = self.values.get(&first).map_or(Format::Auto, |c| c.format);
                        (values, format)
                    }
                    None if !s.starts_with('=') => {
                        (vec![Value::Err(ErrorKind::Name)], Format::Auto)
                    }
                    _ => all(s),
                };
                let mut plot = Plot::default();
                let dots = c.kind == ChartKind::Scatter;
                if dots && c.values.len() != 2 {
                    plot.error =
                        Some("It takes two columns of numbers: one across and one up.".into());
                }
                let (labels, format) = list(&c.labels);
                if matches!(format, Format::Date | Format::DateTime) {
                    plot.at = labels.iter().filter_map(Value::number).collect();
                    if plot.at.len() != labels.len() {
                        plot.at.clear();
                    }
                }
                // First days of months stand for the months.
                let day = |n: f64| date::pattern(n, "d").as_deref() == Some("1");
                let months = !plot.at.is_empty() && plot.at.iter().all(|n| day(*n));
                plot.labels = (labels.iter())
                    .map(|v| match v.number() {
                        Some(n) if months => date::pattern(n, "mmm yy").unwrap_or_default(),
                        _ => value::display(v, format, None),
                    })
                    .collect();
                if let Some(Value::Err(e)) = labels.iter().find(|v| matches!(v, Value::Err(_))) {
                    plot.error = Some(e.explain().into());
                }
                // Dots and lines leave out what isn't there; a bar without a number has no length.
                let gap = if dots || c.kind == ChartKind::Line {
                    f64::NAN
                } else {
                    0.0
                };
                for v in &c.values {
                    let (values, format) = list(v);
                    if let Some(Value::Err(e)) = values.iter().find(|v| matches!(v, Value::Err(_)))
                    {
                        plot.error = Some(e.explain().into());
                    }
                    let like = values.iter().find(|v| v.number().is_some());
                    let mut own = values.iter().filter_map(Value::currency);
                    let first = own.next();
                    if own.any(|c| Some(c) != first) {
                        plot.error = Some(
                            "The amounts are in several currencies. Convert them first.".into(),
                        );
                    }
                    plot.like.push(Figure {
                        value: like.cloned().unwrap_or(Value::Empty),
                        format,
                    });
                    plot.values
                        .push(values.iter().map(|v| v.number().unwrap_or(gap)).collect());
                }
                plot
            })
            .collect();
        for (col, k) in &looks.columns {
            if k.show == Some(Show::Badges) {
                let mut own: BTreeMap<String, Tint> = (k.badges.iter())
                    .map(|(s, t)| (s.trim().to_lowercase(), *t))
                    .collect();
                let mut free = look::BADGES
                    .into_iter()
                    .filter(|t| !k.badges.values().any(|o| o == t))
                    .chain(look::BADGES)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .cycle();
                let rows = Pos::new(*col, u32::from(sheet.header))..Pos::new(*col, end.1);
                for (_, c) in self.values.range(rows) {
                    if let Value::Text(s) = &c.value {
                        own.entry(s.trim().to_lowercase())
                            .or_insert_with(|| free.next().unwrap_or(Tint::Gray));
                    }
                }
                top.badges.insert(*col, own);
            }
            if !matches!(k.show, Some(Show::Bars | Show::Heat)) {
                continue;
            }
            let rows = Pos::new(*col, u32::from(sheet.header))..Pos::new(*col, end.1);
            let found: Vec<&Value> = self
                .values
                .range(rows)
                .map(|(_, c)| &c.value)
                .filter(|v| v.number().is_some())
                .collect();
            // Bars of dollars beside bars of yen would mislead.
            let cur = found.first().and_then(|v| v.currency());
            if found.is_empty() || found.iter().any(|v| v.currency() != cur) {
                continue;
            }
            let ns = found.iter().filter_map(|v| v.number());
            let (lo, mut hi) = ns.fold((f64::MAX, f64::MIN), |(lo, hi), n| (lo.min(n), hi.max(n)));
            let percent = sheet
                .columns
                .get(col)
                .is_some_and(|c| c.format == Format::Percent);
            if percent && k.show == Some(Show::Bars) && lo >= 0.0 && hi <= 1.0 {
                // A bar of 40% is 40% long.
                hi = 1.0;
            }
            top.scales.insert(*col, (lo, hi));
        }
        for rule in &looks.rules {
            let wrong = self.dress(sheet, rule, end, env, &mut top);
            top.wrong.push(wrong);
        }
        top
    }

    /// Finds the cells that pass a rule. Ones an earlier rule dressed keep that. Gives the first
    /// error its formula comes to.
    fn dress(
        &self,
        sheet: &Sheet,
        rule: &Rule,
        end: (u32, u32),
        env: Env<'_>,
        top: &mut Top,
    ) -> Option<ErrorKind> {
        let first = u32::from(sheet.header);
        let area = match rule.on {
            Reach::Column(c) if end.1 > first => {
                Rect::new(Pos::new(c, first), Pos::new(c, end.1 - 1))
            }
            Reach::Column(_) => return None,
            Reach::Cells(r) => r,
        };
        let formula = look::is_formula(&rule.when);
        // Only cells named by letter and number have to be written anew for each cell.
        let moves = !parse::references(&rule.when).is_empty();
        let test = Filter::parse(&rule.when);
        let same = Formula::new(if formula { &rule.when } else { "=0" });
        let mut env = env;
        let mut wrong = None;
        for p in area.iter().filter(|p| !self.hidden.contains(p.row)) {
            let passes = if formula {
                env.at = p;
                let (dc, dr) = (p.col - area.min.col, p.row - area.min.row);
                let value = if moves && (dc, dr) != (0, 0) {
                    let input = parse::shift_input(&rule.when, i64::from(dc), i64::from(dr));
                    env.eval(&Formula::new(&input).expr)
                } else {
                    env.eval(&same.expr)
                };
                match value {
                    Value::Bool(b) => b,
                    Value::Err(e) => {
                        wrong = wrong.or(Some(e));
                        false
                    }
                    v => v.number().is_some_and(|n| n != 0.0),
                }
            } else {
                let value = self.values.get(&p).map_or(&Value::Empty, |c| &c.value);
                test.passes(value, sheet.input(p))
            };
            if !passes {
                continue;
            }
            let wear: &mut Wear = if rule.row {
                top.rows.entry(p.row).or_default()
            } else {
                top.cells.entry(p).or_default()
            };
            *wear = wear.over(rule.wear);
        }
        wrong
    }

    /// Runs every formula once, after the ones it reads, off an explicit stack: a column of ten
    /// thousand running totals is ten thousand deep, more than a browser's call stack holds.
    fn pass(
        &mut self,
        sheet: &Sheet,
        now: f64,
        formulas: &BTreeMap<Pos, Rc<Formula>>,
        names: &Names,
        spilled: &BTreeMap<Pos, Rect>,
    ) {
        let mut used = sheet.used();
        for r in spilled.values() {
            used = (used.0.max(r.max.col + 1), used.1.max(r.max.row + 1));
        }
        let mut marks: HashMap<Pos, Mark> = HashMap::with_capacity(formulas.len());
        let mut stack: Vec<Pos> = Vec::new();
        let locals = Default::default();
        for &root in formulas.keys() {
            stack.push(root);
            while let Some(&p) = stack.last() {
                match marks.get(&p) {
                    Some(Mark::Done) => {
                        stack.pop();
                        continue;
                    }
                    Some(Mark::Open) => {}
                    None => {
                        marks.insert(p, Mark::Open);
                        let depth = stack.len();
                        let mut circular = false;
                        let f = &formulas[&p];
                        let columns = f
                            .columns
                            .iter()
                            .filter_map(|(name, this)| names.rect(name, *this, p));
                        for r in f.reads.iter().copied().chain(columns) {
                            let blocks = spilled
                                .iter()
                                .filter(|(from, b)| **from != p && overlap(**b, r))
                                .map(|(from, _)| *from);
                            for q in reads_in(formulas, r, used).chain(blocks) {
                                match marks.get(&q) {
                                    Some(Mark::Open) => circular = true,
                                    Some(Mark::Done) => {}
                                    None => stack.push(q),
                                }
                            }
                        }
                        if circular {
                            stack.truncate(depth);
                            self.finish(p, Value::Err(ErrorKind::Circular), Format::Auto, sheet);
                            marks.insert(p, Mark::Done);
                            stack.pop();
                            continue;
                        }
                        if stack.len() > depth {
                            continue;
                        }
                    }
                }
                let expr = &formulas[&p].expr;
                let env = Env {
                    values: &self.values,
                    used,
                    at: p,
                    now,
                    seed: &self.seed,
                    names,
                    world: &self.world,
                    hidden: &self.hidden,
                    locals: &locals,
                };
                let result = env.arg(expr);
                let block = match env.block(&result).map(|a| a.grid(&env)) {
                    Some(Ok(g)) if g.rows > 0 && g.cols > 0 => Some(g),
                    Some(Ok(_)) => None,
                    Some(Err(e)) => {
                        self.finish(p, Value::Err(e), Format::Auto, sheet);
                        marks.insert(p, Mark::Done);
                        stack.pop();
                        continue;
                    }
                    None => None,
                };
                match block {
                    Some(g) => {
                        let formats = env.formats_of(expr, g.cols);
                        self.spread(p, &g, &formats, sheet);
                    }
                    None => {
                        let value = match env.scalar(&result) {
                            Value::Empty => Value::Num(0.0),
                            v => v,
                        };
                        let format = env.format_of(expr);
                        self.finish(p, value, format, sheet);
                    }
                }
                marks.insert(p, Mark::Done);
                stack.pop();
            }
        }
    }

    /// Fills the cells below and beside a formula with the block it gives, if they're all free.
    fn spread(&mut self, p: Pos, g: &Grid, formats: &[Format], sheet: &Sheet) {
        let fits = p.col + g.cols <= MAX_COLS && p.row + g.rows <= MAX_ROWS;
        let max = Pos::new(
            (p.col + g.cols - 1).min(MAX_COLS - 1),
            (p.row + g.rows - 1).min(MAX_ROWS - 1),
        );
        let rect = Rect::new(p, max);
        let free =
            fits && !(rect.min.col..=rect.max.col).any(|c| {
                sheet
                    .cells
                    .range(Pos::new(c, rect.min.row)..=Pos::new(c, rect.max.row))
                    .any(|(q, cell)| *q != p && !cell.input.is_empty())
            }) && !self.spills.values().any(|r| overlap(*r, rect));
        if !free {
            self.finish(p, Value::Err(ErrorKind::Spill), Format::Auto, sheet);
            return;
        }
        for r in 0..g.rows {
            for c in 0..g.cols {
                let q = Pos::new(p.col + c, p.row + r);
                let format = formats.get(c as usize).copied().unwrap_or_default();
                match g.get(c, r) {
                    Value::Empty if q != p => {}
                    v => self.finish(q, v, format, sheet),
                }
            }
        }
        self.spills.insert(p, rect);
    }

    fn finish(&mut self, p: Pos, value: Value, inferred: Format, sheet: &Sheet) {
        let style = sheet.style(p);
        let format = if style.format == Format::Auto {
            sheet.result_format(p, &value, inferred)
        } else {
            style.format
        };
        let value = match value {
            Value::Num(n) if style.format == Format::Currency => Value::Money(
                n,
                style.currency.unwrap_or_else(|| locale::current().currency),
            ),
            Value::Num(n) if style.format == Format::Auto => match sheet.result_currency(p) {
                Some(cur) => Value::Money(n, cur),
                None => Value::Num(n),
            },
            v => v,
        };
        self.values.insert(p, Computed { value, format });
    }

    /// What a cell shows.
    pub fn display(&self, sheet: &Sheet, p: Pos) -> String {
        let Some(c) = self.values.get(&p) else {
            return String::new();
        };
        let decimals = sheet
            .style(p)
            .decimals
            .or_else(|| sheet.columns.get(&p.col).and_then(|c| c.decimals));
        let input = sheet.input(p);
        if decimals.is_none() && !input.is_empty() && !input.starts_with('=') {
            match &c.value {
                // A file's `true` stays as it writes it.
                Value::Bool(_) if sheet.file.is_some() => return input.trim().into(),
                // Prices have more decimals than coins do, and hiding them would mislead.
                Value::Money(n, cur) if matches!(c.format, Format::Auto | Format::Currency) => {
                    let s = value::general(*n, 15);
                    let typed = s.split_once('.').map_or(0, |(_, f)| f.len());
                    if typed > cur.places() && typed <= 6 {
                        return value::display(&c.value, c.format, Some(typed as u8));
                    }
                }
                Value::Num(n) if c.format == Format::Auto => {
                    return locale::current().number(&value::general(*n, 15));
                }
                _ => {}
            }
        }
        value::display(&c.value, c.format, decimals)
    }

    /// The value in full, as files and other programs want it.
    pub fn plain(&self, p: Pos) -> String {
        self.values
            .get(&p)
            .map_or_else(String::new, |c| value::plain(&c.value, c.format))
    }

    /// Totals of the rows in view.
    pub fn summary(&self, r: Rect) -> Summary {
        let mut s = Summary::default();
        for c in r.min.col..=r.max.col {
            for (p, v) in self
                .values
                .range(Pos::new(c, r.min.row)..=Pos::new(c, r.max.row))
            {
                if v.value == Value::Empty || self.hidden.contains(p.row) {
                    continue;
                }
                s.filled += 1;
                if let Some(n) = v.value.number() {
                    s.numbers += 1;
                    let cur = v.value.currency();
                    match s.sums.iter_mut().find(|(c, _)| *c == cur) {
                        Some((_, sum)) => *sum += n,
                        None => s.sums.push((cur, n)),
                    }
                    if s.format == Format::Auto {
                        s.format = v.format;
                    }
                }
            }
        }
        s
    }

    /// An amount in another currency, and the rate used. `Err` names the currency and day there
    /// is no rate for, or gives none when the row has no date.
    pub fn convert(&self, p: Pos, to: Cur, on: On) -> Result<(f64, Rate), Option<(Cur, f64)>> {
        let Value::Money(n, cur) = self.value(p) else {
            return Err(None);
        };
        let day = match on {
            On::Day(day) => Some(day),
            On::Column(c) => self.value(Pos::new(c, p.row)).number(),
        };
        if cur == to || n == 0.0 {
            let day = day.unwrap_or(0.0) as i64;
            return Ok((n, Rate { rate: 1.0, day }));
        }
        let day = day.ok_or(None)?;
        let rate = self
            .world
            .rates
            .find(cur, to, day)
            .ok_or(Some((cur, day)))?;
        Ok((n * rate.rate, rate))
    }

    /// The amounts in view in a block, in one currency.
    pub fn total_in(&self, r: Rect, to: Cur, on: On) -> Option<f64> {
        let mut sum = 0.0;
        for c in r.min.col..=r.max.col {
            for (p, v) in self
                .values
                .range(Pos::new(c, r.min.row)..=Pos::new(c, r.max.row))
                .filter(|(p, _)| !self.hidden.contains(p.row))
            {
                if matches!(v.value, Value::Money(..)) {
                    sum += self.convert(*p, to, on).ok()?.0;
                }
            }
        }
        Some(sum)
    }
}

/// Which day's exchange rate an amount takes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum On {
    /// The one in this column of its row.
    Column(u32),
    Day(f64),
}

fn overlap(a: Rect, b: Rect) -> bool {
    a.min.col <= b.max.col
        && b.min.col <= a.max.col
        && a.min.row <= b.max.row
        && b.min.row <= a.max.row
}

/// The data rows that fail a filter. While `formulas` still have to run, tests on their columns
/// let every row through.
fn hidden_rows(
    sheet: &Sheet,
    values: &Values,
    formulas: &BTreeMap<Pos, Rc<Formula>>,
    end: (u32, u32),
) -> Hidden {
    if sheet.filters.is_empty() {
        return Hidden::default();
    }
    (u32::from(sheet.header)..end.1)
        .filter(|row| {
            !sheet.filters.iter().all(|(col, f)| {
                let p = Pos::new(*col, *row);
                if formulas.contains_key(&p) {
                    return true;
                }
                let value = values.get(&p).map_or(&Value::Empty, |c| &c.value);
                f.passes(value, sheet.input(p))
            })
        })
        .collect()
}

/// The formulas inside a rect.
fn reads_in(
    formulas: &BTreeMap<Pos, Rc<Formula>>,
    r: Rect,
    used: (u32, u32),
) -> impl Iterator<Item = Pos> {
    let last = r.max.col.min(used.0.max(1) - 1);
    (r.min.col..=last).flat_map(move |c| {
        formulas
            .range(Pos::new(c, r.min.row)..=Pos::new(c, r.max.row))
            .map(|(p, _)| *p)
    })
}

/// Totals of a selection.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Summary {
    /// By currency, in the order found. Plain numbers have none.
    pub sums: Vec<(Option<Cur>, f64)>,
    pub numbers: usize,
    pub filled: usize,
    pub format: Format,
}
