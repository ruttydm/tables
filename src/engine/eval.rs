//! Evaluates one formula against already computed cells, and works out how its result reads.

use std::cell::{Cell, LazyCell, RefCell};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::Rc;

use super::functions;
use super::fx::Rates;
use super::money::Cur;
use super::parse::{Expr, Far, FarCells, Op};
use super::refs::{Hidden, Pos, Rect};
use super::sheet::Sheet;
use super::value::{ErrorKind, Format, Value};

/// A cell's result and the format it shows in when the user hasn't chosen one.
#[derive(Clone, Debug, PartialEq)]
pub struct Computed {
    pub value: Value,
    pub format: Format,
}

impl Computed {
    /// The format a formula takes over from this cell. A currency goes with the value itself.
    pub fn passes_on(&self) -> Format {
        match self.value {
            Value::Num(_) if self.format != Format::Currency => self.format,
            _ => Format::Auto,
        }
    }
}

pub type Values = BTreeMap<Pos, Computed>;

/// A block of values a formula works out, row by row.
#[derive(Clone, Debug, PartialEq)]
pub struct Grid {
    pub cols: u32,
    pub rows: u32,
    pub cells: Vec<Value>,
}

/// The most cells one formula may give.
const MAX_CELLS: u64 = 2_000_000;

impl Grid {
    pub fn new(cols: u32, rows: u32, mut f: impl FnMut(u32, u32) -> Value) -> Res<Self> {
        if u64::from(cols) * u64::from(rows) > MAX_CELLS {
            return Err(ErrorKind::Num);
        }
        let mut cells = Vec::with_capacity((cols * rows) as usize);
        for r in 0..rows {
            for c in 0..cols {
                cells.push(f(c, r));
            }
        }
        Ok(Self { cols, rows, cells })
    }

    pub fn column(cells: Vec<Value>) -> Self {
        Self {
            cols: 1,
            rows: cells.len() as u32,
            cells,
        }
    }

    pub fn get(&self, c: u32, r: u32) -> Value {
        self.at(c, r).cloned().unwrap_or(Value::Empty)
    }

    pub fn at(&self, c: u32, r: u32) -> Option<&Value> {
        (c < self.cols && r < self.rows).then(|| &self.cells[(r * self.cols + c) as usize])
    }

    pub fn row(&self, r: u32) -> &[Value] {
        &self.cells[(r * self.cols) as usize..((r + 1) * self.cols) as usize]
    }

    /// Keeps whole rows, in the order given.
    pub fn pick(&self, rows: impl IntoIterator<Item = u32>) -> Self {
        let mut cells = Vec::new();
        let mut n = 0;
        for r in rows {
            cells.extend_from_slice(self.row(r));
            n += 1;
        }
        Self {
            cols: self.cols,
            rows: n,
            cells,
        }
    }

    pub fn transposed(&self) -> Self {
        Self::new(self.rows, self.cols, |c, r| self.get(r, c)).expect("no larger than itself")
    }
}

/// Another table, worked out.
pub struct Book {
    pub sheet: Sheet,
    pub calc: super::sheet::Calc,
}

/// Finds other tables by file or title.
pub trait Books {
    fn open(&self, name: &str, from: Option<&PathBuf>) -> Res<Rc<Book>>;
}

/// Exchange rates, read only once a formula needs one.
pub type LazyRates = Rc<LazyCell<Rates, Box<dyn FnOnce() -> Rates>>>;

/// What formulas can reach beyond their own sheet.
#[derive(Clone)]
pub struct World {
    pub rates: LazyRates,
    pub books: Option<Rc<dyn Books>>,
    /// The file the sheet is, which others are named relative to.
    pub path: Option<PathBuf>,
}

impl Default for World {
    fn default() -> Self {
        Self::with(Rates::default())
    }
}

impl World {
    pub fn with(rates: Rates) -> Self {
        Self {
            rates: Rc::new(LazyCell::new(Box::new(move || rates))),
            books: None,
            path: None,
        }
    }
}

/// The columns of a sheet by heading, and the rows they run over.
#[derive(Default)]
pub struct Names {
    columns: BTreeMap<String, u32>,
    /// The first data row and one past the last.
    pub rows: (u32, u32),
}

impl Names {
    pub fn of(sheet: &Sheet) -> Self {
        if !sheet.header {
            return Self::default();
        }
        let (cols, rows) = sheet.data();
        let mut columns = BTreeMap::new();
        for c in 0..cols.max(sheet.used().0) {
            let heading = sheet.input(Pos::new(c, 0)).trim();
            if !heading.is_empty() {
                columns.entry(heading.to_lowercase()).or_insert(c);
            }
        }
        Self {
            columns,
            rows: (1, rows.max(1)),
        }
    }

    pub fn find(&self, name: &str) -> Option<u32> {
        let name = name.trim().to_lowercase();
        self.columns.get(&name).copied().or_else(|| {
            // `net_price` finds `Net price`, so most headings need no brackets.
            let loose = |s: &str| s.replace([' ', '-'], "_");
            let name = loose(&name);
            self.columns
                .iter()
                .find(|(k, _)| loose(k) == name)
                .map(|(_, c)| *c)
        })
    }

    /// The cells a name stands for in a formula at `at`.
    pub fn rect(&self, name: &str, this: bool, at: Pos) -> Option<Rect> {
        let col = self.find(name)?;
        let (first, mut end) = self.rows;
        if this {
            return Some(Rect::cell(Pos::new(col, at.row)));
        }
        // In its own column, a name means the cells above: a total beneath them.
        if at.col == col && at.row >= first && at.row < end {
            end = at.row;
        }
        (end > first).then(|| Rect::new(Pos::new(col, first), Pos::new(col, end - 1)))
    }
}

#[derive(Clone, Copy)]
pub struct Env<'a> {
    pub values: &'a Values,
    /// One past the last row and column holding anything, bounding `A:A`.
    pub used: (u32, u32),
    /// The formula's own cell.
    pub at: Pos,
    /// The local date and time as a serial.
    pub now: f64,
    pub seed: &'a Cell<u64>,
    pub names: &'a Names,
    pub world: &'a World,
    /// Rows a filter hides.
    pub hidden: &'a Hidden,
    /// What `LET` has named, innermost last.
    pub locals: &'a RefCell<Vec<(String, Arg)>>,
}

/// A function argument: ranges stay ranges so functions can treat blanks and text in them as
/// spreadsheets do.
#[derive(Clone, Debug)]
pub enum Arg {
    Val(Value),
    Range(Rect),
    Array(Rc<Grid>),
    Missing,
}

pub type Res<T> = Result<T, ErrorKind>;

/// A block of cells, on the sheet or worked out.
#[derive(Clone, Debug)]
pub enum Area {
    Range(Rect),
    Grid(Rc<Grid>),
}

impl Area {
    pub fn cols(&self) -> u32 {
        match self {
            Self::Range(r) => r.cols(),
            Self::Grid(g) => g.cols,
        }
    }

    pub fn rows(&self) -> u32 {
        match self {
            Self::Range(r) => r.rows(),
            Self::Grid(g) => g.rows,
        }
    }

    pub fn shape(&self) -> (u32, u32) {
        (self.cols(), self.rows())
    }

    pub fn get(&self, env: &Env<'_>, c: u32, r: u32) -> Value {
        match self {
            Self::Range(a) => env.get(Pos::new(a.min.col + c, a.min.row + r)),
            Self::Grid(g) => g.get(c, r),
        }
    }

    /// The filled cells by offset, column by column.
    pub fn filled<'s>(
        &'s self,
        env: &'s Env<'_>,
    ) -> Box<dyn Iterator<Item = ((u32, u32), &'s Value)> + 's> {
        match self {
            Self::Range(a) => {
                let min = a.min;
                Box::new(
                    env.filled(*a)
                        .map(move |(p, v)| ((p.col - min.col, p.row - min.row), v)),
                )
            }
            Self::Grid(g) => Box::new((0..g.cols).flat_map(move |c| {
                (0..g.rows).filter_map(move |r| {
                    let v = g.at(c, r)?;
                    (*v != Value::Empty).then_some(((c, r), v))
                })
            })),
        }
    }

    /// The part in use, so `A:A` isn't a million rows.
    pub fn clipped(&self, env: &Env<'_>) -> (u32, u32) {
        match self {
            Self::Range(a) => env.clip(*a).map_or((0, 0), |r| (r.cols(), r.rows())),
            Self::Grid(g) => (g.cols, g.rows),
        }
    }

    pub fn grid(&self, env: &Env<'_>) -> Res<Rc<Grid>> {
        match self {
            Self::Range(_) => {
                let (cols, rows) = self.clipped(env);
                Ok(Rc::new(Grid::new(cols, rows, |c, r| self.get(env, c, r))?))
            }
            Self::Grid(g) => Ok(g.clone()),
        }
    }
}

impl Env<'_> {
    pub fn get(&self, p: Pos) -> Value {
        self.values
            .get(&p)
            .map_or(Value::Empty, |c| c.value.clone())
    }

    /// The rect cut to the part of the sheet in use.
    pub fn clip(&self, r: Rect) -> Option<Rect> {
        let (cols, rows) = self.used;
        (r.min.col < cols && r.min.row < rows).then(|| Rect {
            min: r.min,
            max: Pos::new(r.max.col.min(cols - 1), r.max.row.min(rows - 1)),
        })
    }

    /// The non-empty cells in a rect, column by column.
    pub fn filled(&self, r: Rect) -> impl Iterator<Item = (Pos, &Value)> {
        self.clip(r).into_iter().flat_map(move |r| {
            (r.min.col..=r.max.col).flat_map(move |c| {
                self.values
                    .range(Pos::new(c, r.min.row)..=Pos::new(c, r.max.row))
                    .filter(|(_, v)| v.value != Value::Empty)
                    .map(|(p, v)| (*p, &v.value))
            })
        })
    }

    /// One value, for where only one will do.
    pub fn eval(&self, e: &Expr) -> Value {
        self.scalar(&self.arg(e))
    }

    /// Everything an expression gives.
    pub fn arg(&self, e: &Expr) -> Arg {
        self.try_arg(e).unwrap_or_else(|e| Arg::Val(Value::Err(e)))
    }

    pub fn scalar(&self, a: &Arg) -> Value {
        match a {
            Arg::Val(v) => v.clone(),
            Arg::Missing => Value::Empty,
            Arg::Range(r) if r.is_single() => self.get(r.min),
            Arg::Array(g) if (g.cols, g.rows) == (1, 1) => g.get(0, 0),
            Arg::Range(_) | Arg::Array(_) => Value::Err(ErrorKind::Value),
        }
    }

    /// The argument as a block, when it's more than one cell.
    pub fn block(&self, a: &Arg) -> Option<Area> {
        match a {
            Arg::Range(r) if !r.is_single() => Some(Area::Range(*r)),
            Arg::Array(g) if (g.cols, g.rows) != (1, 1) => Some(Area::Grid(g.clone())),
            _ => None,
        }
    }

    fn try_arg(&self, e: &Expr) -> Res<Arg> {
        let val = |v: Value| Ok(Arg::Val(v));
        match e {
            Expr::Num(n) => val(Value::Num(*n)),
            Expr::Str(s) => val(Value::text(s.as_str())),
            Expr::Bool(b) => val(Value::Bool(*b)),
            Expr::Err(e) => Err(*e),
            Expr::Done(v) => val(v.clone()),
            Expr::Missing => Ok(Arg::Missing),
            Expr::Ref(r) => Ok(Arg::Range(r.rect())),
            Expr::Column { name, this } => self.named(name, *this),
            Expr::Far(f) => self.far(f),
            Expr::Neg(a) => self.each(&self.arg(a), &Arg::Missing, |a, _| {
                Ok(match a {
                    Value::Money(n, c) => Value::Money(-n, *c),
                    a => Value::num(-a.as_num()?),
                })
            }),
            Expr::Plus(a) => Ok(self.arg(a)),
            Expr::Percent(a) => self.each(&self.arg(a), &Arg::Missing, |a, _| {
                Ok(Value::amount(a.as_num()? / 100.0, a.currency()))
            }),
            Expr::Binary(op, a, b) => {
                self.each(&self.arg(a), &self.arg(b), |a, b| binary(*op, a, b))
            }
            Expr::Call(name, args) => functions::call(self, name, args),
        }
    }

    fn named(&self, name: &str, this: bool) -> Res<Arg> {
        if !this {
            let locals = self.locals.borrow();
            if let Some((_, a)) = locals
                .iter()
                .rev()
                .find(|(n, _)| n.eq_ignore_ascii_case(name))
            {
                return Ok(a.clone());
            }
        }
        if self.names.find(name).is_none() {
            return Err(ErrorKind::Name);
        }
        Ok(match self.names.rect(name, this, self.at) {
            Some(r) => Arg::Range(r),
            // A column with no rows yet.
            None => Arg::Val(Value::Empty),
        })
    }

    /// Another table, and which of its cells a formula means.
    fn far_cells(&self, f: &Far) -> Res<(Rc<Book>, Rect)> {
        let books = self.world.books.as_ref().ok_or(ErrorKind::Ref)?;
        let book = books.open(&f.book, self.world.path.as_ref())?;
        let rect = match &f.cells {
            // `prices.csv!nw2031` looks like a cell. When there's none there but a column is
            // called that, the column is meant.
            FarCells::Ref(r) if r.rect().is_single() => {
                let at = r.rect().min;
                let (_, rows) = book.calc.extent(&book.sheet);
                (at.row >= rows)
                    .then(|| {
                        Names::of(&book.sheet).rect(
                            &at.to_string(),
                            false,
                            Pos::new(u32::MAX, u32::MAX),
                        )
                    })
                    .flatten()
                    .unwrap_or(r.rect())
            }
            FarCells::Ref(r) => r.rect(),
            FarCells::Column(name) => Names::of(&book.sheet)
                .rect(name, false, Pos::new(u32::MAX, u32::MAX))
                .ok_or(ErrorKind::Name)?,
        };
        Ok((book, rect))
    }

    fn far(&self, f: &Far) -> Res<Arg> {
        let (book, rect) = self.far_cells(f)?;
        let (cols, rows) = book.calc.extent(&book.sheet);
        if rect.is_single() {
            return Ok(Arg::Val(book.calc.value(rect.min)));
        }
        if rect.min.col >= cols || rect.min.row >= rows {
            return Ok(Arg::Val(Value::Empty));
        }
        let max = Pos::new(rect.max.col.min(cols - 1), rect.max.row.min(rows - 1));
        let rect = Rect::new(rect.min, max);
        Ok(Arg::Array(Rc::new(Grid::new(
            rect.cols(),
            rect.rows(),
            |c, r| {
                book.calc
                    .value(Pos::new(rect.min.col + c, rect.min.row + r))
            },
        )?)))
    }

    /// Runs `f` on two values, or on each pair of cells when either is a block. A single row,
    /// column or value goes with every cell of the other.
    fn each(&self, a: &Arg, b: &Arg, f: impl Fn(&Value, &Value) -> Res<Value>) -> Res<Arg> {
        let run = |a: &Value, b: &Value| {
            for v in [a, b] {
                if let Value::Err(e) = v {
                    return Value::Err(*e);
                }
            }
            f(a, b).unwrap_or_else(Value::Err)
        };
        let (x, y) = (self.block(a), self.block(b));
        if x.is_none() && y.is_none() {
            return Ok(Arg::Val(run(&self.scalar(a), &self.scalar(b))));
        }
        let shape = |a: &Option<Area>| a.as_ref().map_or((1, 1), |a| a.clipped(self));
        let ((ac, ar), (bc, br)) = (shape(&x), shape(&y));
        let fixed = (self.scalar(a), self.scalar(b));
        let cell =
            |area: &Option<Area>, fixed: &Value, (w, h): (u32, u32), c: u32, r: u32| match area {
                None => fixed.clone(),
                Some(area) => {
                    let (c, r) = (if w == 1 { 0 } else { c }, if h == 1 { 0 } else { r });
                    if c < w && r < h {
                        area.get(self, c, r)
                    } else {
                        Value::Err(ErrorKind::NA)
                    }
                }
            };
        Ok(Arg::Array(Rc::new(Grid::new(
            ac.max(bc),
            ar.max(br),
            |c, r| {
                run(
                    &cell(&x, &fixed.0, (ac, ar), c, r),
                    &cell(&y, &fixed.1, (bc, br), c, r),
                )
            },
        )?)))
    }

    /// The format a formula's result takes from the cells it reads: a sum of dollars is dollars.
    pub fn format_of(&self, e: &Expr) -> Format {
        use Format::{Auto, Currency, Date, DateTime, Percent, Text};
        let or = |a: Format, b: Format| if a == Auto { b } else { a };
        match e {
            Expr::Ref(r) => self.range_format(r.rect()),
            Expr::Far(f) => self.far_cells(f).map_or(Auto, |(book, r)| {
                (r.min.row..=r.max.row)
                    .take(8)
                    .map(|row| book.calc.passes_on(Pos::new(r.min.col, row)))
                    .find(|f| *f != Auto)
                    .unwrap_or(Auto)
            }),
            Expr::Column { name, this } => self
                .names
                .rect(name, *this, self.at)
                .map_or(Auto, |r| self.range_format(r)),
            Expr::Neg(a) | Expr::Plus(a) => self.format_of(a),
            Expr::Percent(_) => Percent,
            Expr::Binary(op, a, b) => {
                let (a, b) = (self.format_of(a), self.format_of(b));
                match op {
                    Op::Sub if matches!(a, Date | DateTime) && matches!(b, Date | DateTime) => Auto,
                    Op::Add | Op::Sub => or(a, b),
                    Op::Mul if a == Percent => b,
                    Op::Mul if b == Percent => a,
                    Op::Mul => or(a, b),
                    Op::Div if a == b => Auto,
                    Op::Div | Op::Pow => a,
                    _ => Auto,
                }
            }
            Expr::Call(name, args) => {
                let first = |from: usize, to: usize| {
                    args.iter()
                        .take(to)
                        .skip(from)
                        .map(|a| self.format_of(a))
                        .find(|f| *f != Auto)
                        .unwrap_or(Auto)
                };
                match name.as_str() {
                    "SUM" | "AVERAGE" | "MIN" | "MAX" | "MEDIAN" | "MODE" | "IFERROR" | "IFNA"
                    | "VSTACK" | "HSTACK" => first(0, args.len()),
                    "FILTER" | "UNIQUE" | "SORT" | "TAKE" | "DROP" | "TRANSPOSE" | "SORTBY"
                    | "PERCENTILE" | "QUARTILE" | "MROUND" => first(0, 1),
                    "LET" => first(args.len().saturating_sub(1), args.len()),
                    "SUBTOTAL" => first(1, args.len()),
                    "ROUND" | "ROUNDUP" | "ROUNDDOWN" | "CEILING" | "FLOOR" | "INT" | "TRUNC"
                    | "ABS" | "LARGE" | "SMALL" | "STDEV" | "SUMIFS" | "AVERAGEIFS" | "MINIFS"
                    | "MAXIFS" | "INDEX" => first(0, 1),
                    "SUMIF" | "AVERAGEIF" => first(if args.len() > 2 { 2 } else { 0 }, args.len()),
                    "IF" => first(1, 3),
                    "CHOOSE" | "IFS" => first(1, 2),
                    "XLOOKUP" => first(2, 3),
                    "VLOOKUP" => match (args.get(1), args.get(2)) {
                        (Some(Expr::Ref(r)), Some(Expr::Num(n))) if *n >= 1.0 => {
                            let r = r.rect();
                            let col = r.min.col + *n as u32 - 1;
                            self.range_format(Rect::new(
                                Pos::new(col, r.min.row),
                                Pos::new(col, r.max.row),
                            ))
                        }
                        _ => Auto,
                    },
                    "TODAY" | "DATE" | "EDATE" | "EOMONTH" | "DATEVALUE" | "WORKDAY" => Date,
                    "NOW" => DateTime,
                    "IRR" | "XIRR" | "RATE" => Percent,
                    "PMT" | "FV" | "PV" | "NPV" | "XNPV" | "IPMT" | "PPMT" => Currency,
                    _ => Auto,
                }
            }
            _ => Auto,
        }
        .pipe(|f| if f == Text { Auto } else { f })
    }

    /// The format of each column of a block. Rows picked from a table keep theirs.
    pub fn formats_of(&self, e: &Expr, cols: u32) -> Vec<Format> {
        let each = |r: Rect| -> Vec<Format> {
            (r.min.col..=r.max.col.min(r.min.col + cols - 1))
                .map(|c| {
                    self.range_format(Rect::new(Pos::new(c, r.min.row), Pos::new(c, r.max.row)))
                })
                .collect()
        };
        match e {
            Expr::Ref(r) => each(r.rect()),
            Expr::Call(name, args)
                if matches!(
                    name.as_str(),
                    "FILTER" | "SORT" | "UNIQUE" | "TAKE" | "DROP" | "SORTBY"
                ) && !args.is_empty() =>
            {
                self.formats_of(&args[0], cols)
            }
            Expr::Call(name, args) if name == "GROUPBY" && args.len() > 1 => {
                let mut out = self.formats_of(&args[0], cols - 1);
                out.resize(cols as usize - 1, Format::Auto);
                out.push(self.format_of(&args[1]));
                out
            }
            Expr::Call(name, args) if name == "HSTACK" => {
                args.iter().map(|a| self.format_of(a)).collect()
            }
            e => vec![self.format_of(e); cols as usize],
        }
    }

    /// The first format found near the top of a range, which is enough for a column of like values.
    fn range_format(&self, r: Rect) -> Format {
        self.filled(r)
            .take(8)
            .filter_map(|(p, _)| self.values.get(&p))
            .map(Computed::passes_on)
            .find(|f| *f != Format::Auto)
            .unwrap_or_default()
    }
}

/// The currency two amounts share. A plain number goes with either.
pub fn shared(a: Option<Cur>, b: Option<Cur>) -> Res<Option<Cur>> {
    match (a, b) {
        (Some(x), Some(y)) if x != y => Err(ErrorKind::Currency),
        (a, b) => Ok(a.or(b)),
    }
}

fn binary(op: Op, a: &Value, b: &Value) -> Res<Value> {
    let both = || Ok::<_, ErrorKind>((a.as_num()?, b.as_num()?));
    let (x, y) = (a.currency(), b.currency());
    let ordered = |f: fn(std::cmp::Ordering) -> bool| {
        shared(x, y)?;
        Ok(Value::Bool(f(a.compare(b))))
    };
    match op {
        Op::Add | Op::Sub => {
            let (m, n) = both()?;
            let n = if op == Op::Add { m + n } else { m - n };
            Ok(Value::amount(n, shared(x, y)?))
        }
        Op::Mul => {
            let (m, n) = both()?;
            Ok(Value::amount(m * n, shared(x, y)?))
        }
        Op::Div => {
            let (m, n) = both()?;
            if n == 0.0 {
                return Err(ErrorKind::Div0);
            }
            let cur = shared(x, y)?;
            // Euros over euros is a ratio; so is anything over an amount.
            Ok(Value::amount(m / n, if y.is_some() { None } else { cur }))
        }
        Op::Pow => {
            let (m, n) = both()?;
            Ok(Value::num(m.powf(n)))
        }
        Op::Concat => Ok(Value::text(format!("{}{}", a.as_text()?, b.as_text()?))),
        Op::Eq => Ok(Value::Bool(a.compare(b).is_eq())),
        Op::Ne => Ok(Value::Bool(a.compare(b).is_ne())),
        Op::Lt => ordered(std::cmp::Ordering::is_lt),
        Op::Le => ordered(std::cmp::Ordering::is_le),
        Op::Gt => ordered(std::cmp::Ordering::is_gt),
        Op::Ge => ordered(std::cmp::Ordering::is_ge),
    }
}

trait Pipe: Sized {
    fn pipe<T>(self, f: impl FnOnce(Self) -> T) -> T {
        f(self)
    }
}
impl Pipe for Format {}
