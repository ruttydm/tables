//! The spreadsheet functions, and the names and signatures autocomplete shows.

use std::cmp::Ordering;

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::rc::Rc;

use super::date;
use super::eval::{Area, Arg, Env, Grid, Res, shared};
use super::locale::Locale;
use super::money::Cur;
use super::parse::Expr;
use super::refs::Rect;
use super::value::{ErrorKind, Format, Value, display_in, grouped, round_half_up};

pub struct Function {
    pub name: &'static str,
    pub args: &'static str,
    pub help: &'static str,
}

macro_rules! functions {
    ($($name:literal $args:literal $help:literal;)*) => {
        &[$(Function { name: $name, args: $args, help: $help }),*]
    };
}

/// The functions people reach for most, offered before the rest while typing a name.
pub const COMMON: [&str; 12] = [
    "SUM", "AVERAGE", "COUNT", "IF", "MAX", "MIN", "ROUND", "TODAY", "COUNTIF", "SUMIF", "VLOOKUP",
    "XLOOKUP",
];

/// Alphabetical, so prefix matches read in order.
pub const FUNCTIONS: &[Function] = functions! {
    "ABS" "number" "Size of a number without its sign";
    "AND" "condition, …" "True when every condition is true";
    "AVERAGE" "range, …" "Mean of the numbers";
    "AVERAGEIF" "range, criterion, [average_range]" "Mean of the cells that match";
    "AVERAGEIFS" "average_range, range, criterion, …" "Mean of the cells that match every criterion";
    "CEILING" "number, [multiple]" "Rounds up to a multiple";
    "CHOOSE" "index, value1, …" "Picks a value by position";
    "COLUMN" "[cell]" "Column number of a cell";
    "COLUMNS" "range" "Number of columns in a range";
    "CONCAT" "text, …" "Joins text together";
    "CONCATENATE" "text, …" "Joins text together";
    "CORREL" "range1, range2" "How closely two ranges move together, -1 to 1";
    "COS" "angle" "Cosine of an angle in radians";
    "COUNT" "range, …" "How many cells hold numbers";
    "COUNTA" "range, …" "How many cells aren’t empty";
    "COUNTBLANK" "range" "How many cells are empty";
    "COUNTIF" "range, criterion" "How many cells match";
    "COUNTIFS" "range, criterion, …" "How many rows match every criterion";
    "COUNTUNIQUE" "range, …" "How many different values";
    "CURRENCY" "amount" "The currency code of an amount";
    "DATE" "year, month, day" "Makes a date";
    "DATEDIF" "start, end, unit" "Whole years, months or days between dates: \"y\", \"m\", \"d\"";
    "DATEVALUE" "text" "Turns text into a date";
    "DAY" "date" "Day of the month";
    "DAYS" "end, start" "Days between two dates";
    "DROP" "range, rows, [columns]" "A range without its first rows, or last if negative";
    "EDATE" "date, months" "The same day some months away";
    "EOMONTH" "date, months" "Last day of a month";
    "EXACT" "text1, text2" "True when texts match exactly";
    "EXP" "power" "e raised to a power";
    "FILTER" "range, condition, …, [if_none]" "The rows that meet every condition";
    "FIND" "search, text, [start]" "Position of text, matching case";
    "FLOOR" "number, [multiple]" "Rounds down to a multiple";
    "FV" "rate, periods, payment, [present_value]" "Future value of an investment";
    "FX" "from, to, date" "Exchange rate on a date, or an amount converted at it";
    "GEOMEAN" "range, …" "Geometric mean";
    "GROUPBY" "keys, values, function" "Totals by key: SUM, COUNT, AVERAGE, MIN or MAX";
    "HLOOKUP" "value, range, row, [sorted]" "Finds a value in the first row";
    "HOUR" "time" "Hour of a time";
    "HSTACK" "range, …" "Puts ranges side by side";
    "IF" "condition, if_true, [if_false]" "Chooses between two values";
    "IFERROR" "value, fallback" "Replaces an error";
    "IFNA" "value, fallback" "Replaces #N/A";
    "IFS" "condition, value, …" "The first value whose condition is true";
    "INDEX" "range, row, [column]" "The cell at a position in a range";
    "INT" "number" "Rounds down to a whole number";
    "IPMT" "rate, period, periods, present_value" "Interest part of a loan payment";
    "IRR" "cash_flows, [guess]" "Rate of return of regular cash flows";
    "ISBLANK" "cell" "True for an empty cell";
    "ISERROR" "value" "True for an error";
    "ISEVEN" "number" "True for an even number";
    "ISNA" "value" "True for #N/A";
    "ISNUMBER" "value" "True for a number";
    "ISODD" "number" "True for an odd number";
    "ISOWEEKNUM" "date" "ISO week number";
    "ISTEXT" "value" "True for text";
    "LARGE" "range, n" "The nth largest number";
    "LEFT" "text, [count]" "The first characters";
    "LEN" "text" "How many characters";
    "LET" "name, value, …, result" "Names values to use in the result";
    "LN" "number" "Natural logarithm";
    "LOG" "number, [base]" "Logarithm, base 10 by default";
    "LOG10" "number" "Base 10 logarithm";
    "LOWER" "text" "Makes text lowercase";
    "MATCH" "value, range, [type]" "Position of a value in a range";
    "MAX" "range, …" "Largest number";
    "MAXIFS" "max_range, range, criterion, …" "Largest number that matches";
    "MEDIAN" "range, …" "Middle number";
    "MID" "text, start, count" "Characters from the middle";
    "MIN" "range, …" "Smallest number";
    "MINIFS" "min_range, range, criterion, …" "Smallest number that matches";
    "MINUTE" "time" "Minute of a time";
    "MOD" "number, divisor" "Remainder after dividing";
    "MODE" "range, …" "Most common number";
    "MONEY" "number, currency" "Gives a plain number a currency";
    "MONTH" "date" "Month number";
    "MROUND" "number, multiple" "Rounds to the nearest multiple";
    "NETWORKDAYS" "start, end" "Weekdays between two dates";
    "NOT" "condition" "Reverses true and false";
    "NOW" "" "Current date and time";
    "NPER" "rate, payment, present_value, [future_value]" "Periods needed to pay off a loan";
    "NPV" "rate, range, …" "Net present value of cash flows";
    "OR" "condition, …" "True when any condition is true";
    "PERCENTILE" "range, share" "The value a share of numbers are under";
    "PI" "" "3.14159…";
    "PMT" "rate, periods, present_value, [future_value]" "Payment on a loan";
    "POWER" "number, power" "Raises to a power";
    "PPMT" "rate, period, periods, present_value" "Principal part of a loan payment";
    "PRODUCT" "range, …" "Multiplies the numbers";
    "PROPER" "text" "Capitalizes Each Word";
    "PV" "rate, periods, payment, [future_value]" "Present value of an investment";
    "QUARTER" "date" "Quarter of the year";
    "QUARTILE" "range, quarter" "The value at a quarter of the numbers";
    "RAND" "" "Random number from 0 to 1";
    "RANDBETWEEN" "low, high" "Random whole number";
    "RANK" "number, range, [ascending]" "Position when sorted";
    "RATE" "periods, payment, present_value, [future_value]" "Interest rate per period";
    "REPT" "text, times" "Repeats text";
    "RIGHT" "text, [count]" "The last characters";
    "ROUND" "number, [places]" "Rounds to a number of places";
    "ROUNDDOWN" "number, [places]" "Rounds toward zero";
    "ROUNDUP" "number, [places]" "Rounds away from zero";
    "ROW" "[cell]" "Row number of a cell";
    "ROWS" "range" "Number of rows in a range";
    "SEARCH" "search, text, [start]" "Position of text, ignoring case";
    "SEQUENCE" "rows, [columns], [start], [step]" "A run of numbers";
    "SIGN" "number" "1, 0 or −1";
    "SIN" "angle" "Sine of an angle in radians";
    "SMALL" "range, n" "The nth smallest number";
    "SORT" "range, [column], [order]" "Sorts rows; order -1 is descending";
    "SORTBY" "range, by, [order]" "Sorts rows by another range";
    "SPARK" "range, …" "Draws the numbers as a small line";
    "SQRT" "number" "Square root";
    "STDEV" "range, …" "Standard deviation of a sample";
    "STDEVP" "range, …" "Spread of a whole population";
    "SUBSTITUTE" "text, search, replacement" "Replaces text";
    "SUBTOTAL" "function, range, …" "Totals the rows a filter leaves in view; 9 is SUM";
    "SUM" "range, …" "Adds the numbers";
    "SUMIF" "range, criterion, [sum_range]" "Adds the cells that match";
    "SUMIFS" "sum_range, range, criterion, …" "Adds the cells that match every criterion";
    "SUMIN" "currency, amounts, dates" "Totals amounts in one currency, each at its own date’s rate";
    "SUMPRODUCT" "range1, range2, …" "Multiplies ranges together, then adds";
    "SWITCH" "value, case, result, …, [default]" "Matches a value against cases";
    "TAKE" "range, rows, [columns]" "The first rows, or last if negative";
    "TAN" "angle" "Tangent of an angle in radians";
    "TEXT" "number, format" "Formats a number as text";
    "TEXTAFTER" "text, separator, [which]" "Text after a separator, -1 for the last";
    "TEXTBEFORE" "text, separator, [which]" "Text before a separator, -1 for the last";
    "TEXTJOIN" "separator, skip_empty, text, …" "Joins text with a separator";
    "TEXTSPLIT" "text, separator" "Splits text across cells";
    "TODAY" "" "Today’s date";
    "TRANSPOSE" "range" "Turns rows into columns";
    "TRIM" "text" "Removes extra spaces";
    "TRUNC" "number, [places]" "Cuts off decimals";
    "UNIQUE" "range" "The different rows, once each";
    "UPPER" "text" "Makes text uppercase";
    "VALUE" "text" "Turns text into a number";
    "VAR" "range, …" "Variance of a sample";
    "VLOOKUP" "value, range, column, [sorted]" "Finds a value in the first column";
    "VSTACK" "range, …" "Puts ranges below each other";
    "WEEKDAY" "date, [type]" "Day of the week, Sunday is 1";
    "WEEKNUM" "date" "Week number, from 1 January";
    "WORKDAY" "date, days" "The date some weekdays away";
    "XIRR" "cash_flows, dates, [guess]" "Yearly rate of return of dated cash flows";
    "XLOOKUP" "value, lookup_range, result_range, [if_missing]" "Finds a value and returns its match";
    "XNPV" "rate, cash_flows, dates" "Present value of dated cash flows";
    "XOR" "condition, …" "True when an odd number are true";
    "YEAR" "date" "Year of a date";
    "YEARFRAC" "start, end" "Years between two dates, as a fraction";
};

const BAD: ErrorKind = ErrorKind::Value;

/// Most text one formula may build, so `REPT` can't exhaust memory.
const MAX_TEXT: usize = 32_768;

/// Evaluated arguments with typed access. `a.num(1)?` reads the second as a number.
struct Args<'e, 'v> {
    env: &'e Env<'v>,
    args: &'e [Expr],
}

impl Args<'_, '_> {
    fn len(&self) -> usize {
        self.args.len()
    }

    fn has(&self, i: usize) -> bool {
        self.args
            .get(i)
            .is_some_and(|a| !matches!(a, Expr::Missing))
    }

    /// The scalar argument, errors included.
    fn raw(&self, i: usize) -> Res<Value> {
        self.args.get(i).map(|e| self.env.eval(e)).ok_or(BAD)
    }

    fn val(&self, i: usize) -> Res<Value> {
        match self.raw(i)? {
            Value::Err(e) => Err(e),
            v => Ok(v),
        }
    }

    fn num(&self, i: usize) -> Res<f64> {
        self.raw(i)?.as_num()
    }

    fn num_or(&self, i: usize, default: f64) -> Res<f64> {
        if self.has(i) {
            self.num(i)
        } else {
            Ok(default)
        }
    }

    /// A whole number that fits a count or a position.
    fn int(&self, i: usize) -> Res<i64> {
        let n = self.num(i)?.floor();
        if n.abs() < 1e9 {
            Ok(n as i64)
        } else {
            Err(ErrorKind::Num)
        }
    }

    fn text(&self, i: usize) -> Res<String> {
        Ok(self.raw(i)?.as_text()?.to_string())
    }

    /// A block of cells. One value is a block of one.
    fn area(&self, i: usize) -> Res<Area> {
        match self.args.get(i).map(|e| self.env.arg(e)) {
            Some(Arg::Range(r)) => Ok(Area::Range(r)),
            Some(Arg::Array(g)) => Ok(Area::Grid(g)),
            Some(Arg::Val(Value::Err(e))) => Err(e),
            Some(Arg::Val(v)) => Ok(Area::Grid(Rc::new(Grid::column(vec![v])))),
            _ => Err(BAD),
        }
    }

    /// Cells on the sheet, where only their place matters.
    fn range(&self, i: usize) -> Res<Rect> {
        match self.args.get(i).map(|e| self.env.arg(e)) {
            Some(Arg::Range(r)) => Ok(r),
            Some(Arg::Val(Value::Err(e))) => Err(e),
            _ => Err(BAD),
        }
    }

    fn grid(&self, i: usize) -> Res<Rc<Grid>> {
        self.area(i)?.grid(self.env)
    }

    /// The numbers in arguments `from..`. Text and booleans inside ranges are skipped; ones
    /// written as arguments are converted.
    fn nums(&self, from: usize) -> Res<Vec<f64>> {
        Ok(self.numbers(from, false)?.0)
    }

    /// [`Args::nums`] and the currency they share. Different currencies are an error.
    fn amounts(&self, from: usize) -> Res<(Vec<f64>, Option<Cur>)> {
        self.numbers(from, true)
    }

    fn numbers(&self, from: usize, alike: bool) -> Res<(Vec<f64>, Option<Cur>)> {
        let mut out = Vec::new();
        let mut cur = None;
        for e in self.args.iter().skip(from) {
            let arg = self.env.arg(e);
            let area = match arg {
                Arg::Missing => {
                    out.push(0.0);
                    continue;
                }
                Arg::Val(v) => {
                    out.push(v.as_num()?);
                    if alike {
                        cur = shared(cur, v.currency())?;
                    }
                    continue;
                }
                Arg::Range(r) => Area::Range(r),
                Arg::Array(g) => Area::Grid(g),
            };
            for (_, v) in area.filled(self.env) {
                match v {
                    Value::Num(n) => out.push(*n),
                    Value::Money(n, c) => {
                        out.push(*n);
                        if alike {
                            cur = shared(cur, Some(*c))?;
                        }
                    }
                    Value::Err(e) => return Err(*e),
                    _ => {}
                }
            }
        }
        Ok((out, cur))
    }

    /// Every value from arguments `from..`, row by row, skipping empty cells.
    fn values(&self, from: usize) -> Vec<Value> {
        let mut out = Vec::new();
        for e in self.args.iter().skip(from) {
            let area = match self.env.arg(e) {
                Arg::Missing => {
                    out.push(Value::Empty);
                    continue;
                }
                Arg::Val(v) => {
                    out.push(v);
                    continue;
                }
                Arg::Range(r) => Area::Range(r),
                Arg::Array(g) => Area::Grid(g),
            };
            let mut cells: Vec<_> = area.filled(self.env).collect();
            cells.sort_by_key(|((c, r), _)| (*r, *c));
            out.extend(cells.into_iter().map(|(_, v)| v.clone()));
        }
        out
    }

    fn bools(&self) -> Res<Vec<bool>> {
        let vals = self.values(0);
        let out: Vec<bool> = vals
            .iter()
            .filter(|v| !matches!(v, Value::Text(_)))
            .map(Value::as_bool)
            .collect::<Res<_>>()?;
        if out.is_empty() { Err(BAD) } else { Ok(out) }
    }

    /// The offsets matching every `range, criterion` pair from argument `from` on.
    fn matching(&self, from: usize) -> Res<Vec<(u32, u32)>> {
        if self.len() <= from || !(self.len() - from).is_multiple_of(2) {
            return Err(BAD);
        }
        let mut pairs = Vec::new();
        for i in (from..self.len()).step_by(2) {
            pairs.push((self.area(i)?, Criterion::new(&self.val(i + 1)?)));
        }
        let shape = pairs[0].0.shape();
        if pairs.iter().any(|(r, _)| r.shape() != shape) {
            return Err(BAD);
        }
        // Start from a criterion only filled cells can meet when there is one.
        let lead = pairs.iter().position(|(_, c)| !c.matches(&Value::Empty));
        let hits: Vec<(u32, u32)> = match lead {
            Some(i) => {
                let (r, c) = &pairs[i];
                r.filled(self.env)
                    .filter(|(_, v)| c.matches(v))
                    .map(|(at, _)| at)
                    .collect()
            }
            None => {
                let (w, h) = pairs[0].0.clipped(self.env);
                (0..h).flat_map(|r| (0..w).map(move |c| (c, r))).collect()
            }
        };
        Ok(hits
            .into_iter()
            .filter(|(x, y)| {
                pairs
                    .iter()
                    .all(|(r, c)| c.matches(&r.get(self.env, *x, *y)))
            })
            .collect())
    }

    /// The numbers in `target` at the offsets that match, and their currency.
    fn matched_nums(&self, target: Area, from: usize) -> Res<(Vec<f64>, Option<Cur>)> {
        self.nums_at(&target, self.matching(from)?)
    }

    fn nums_at(&self, target: &Area, hits: Vec<(u32, u32)>) -> Res<(Vec<f64>, Option<Cur>)> {
        let mut out = Vec::new();
        let mut cur = None;
        for (c, r) in hits {
            match target.get(self.env, c, r) {
                Value::Num(n) => out.push(n),
                Value::Money(n, c) => {
                    out.push(n);
                    cur = shared(cur, Some(c))?;
                }
                Value::Err(e) => return Err(e),
                _ => {}
            }
        }
        Ok((out, cur))
    }

    /// A date in each row of `i`, or one date for all.
    #[expect(clippy::type_complexity)]
    fn dates(&self, i: usize) -> Res<Box<dyn Fn(u32, u32) -> Res<f64> + '_>> {
        let area = self.area(i)?;
        let one = area.shape() == (1, 1);
        Ok(Box::new(move |c, r| {
            let v = if one {
                area.get(self.env, 0, 0)
            } else {
                area.get(self.env, c, r)
            };
            match v {
                Value::Empty => Err(ErrorKind::Rate),
                v => v.as_num(),
            }
        }))
    }

    fn cur(&self, i: usize) -> Res<Cur> {
        let v = self.val(i)?;
        match &v {
            Value::Money(_, c) => Ok(*c),
            v => Cur::named(&v.as_text()?).ok_or(BAD),
        }
    }

    /// The index of a value along a one-dimensional range. `approx` finds the last value not
    /// greater than it, in ascending data.
    fn position(&self, want: &Value, r: &Area, approx: bool) -> Res<u32> {
        let vertical = r.cols() == 1;
        if !vertical && r.rows() != 1 {
            return Err(ErrorKind::NA);
        }
        let mut cells = r.filled(self.env).filter(|(_, v)| kind(v) == kind(want));
        let found = if approx {
            cells.take_while(|(_, v)| v.compare(want).is_le()).last()
        } else {
            let c = Criterion::equals(want);
            cells.find(|(_, v)| c.matches(v))
        };
        found
            .map(|((c, r), _)| if vertical { r } else { c })
            .ok_or(ErrorKind::NA)
    }
}

/// Values of one kind can be compared. An amount compares as a number.
fn kind(v: &Value) -> u8 {
    match v {
        Value::Empty => 0,
        Value::Num(_) | Value::Money(..) => 1,
        Value::Text(_) => 2,
        Value::Bool(_) => 3,
        Value::Err(_) => 4,
        Value::Spark(_) => 5,
    }
}

/// Compares amounts by number when only one side names a currency, as `>100` does.
fn same(a: &Value, b: &Value) -> bool {
    kind(a) == kind(b) && a.compare(b).is_eq()
}

/// A `COUNTIF`-style test: `">=10"`, `"<>done"`, `"a*"`, or a plain value to equal.
struct Criterion {
    op: Ordering3,
    want: Value,
    pattern: Option<Vec<char>>,
    /// Whether text that reads as the number wanted will do: `"2025"` in a column of text.
    loose: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Ordering3 {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

impl Criterion {
    fn new(v: &Value) -> Self {
        let Value::Text(s) = v else {
            return Self {
                loose: true,
                ..Self::equals(v)
            };
        };
        let ops = [
            ("<>", Ordering3::Ne),
            ("<=", Ordering3::Le),
            (">=", Ordering3::Ge),
            ("<", Ordering3::Lt),
            (">", Ordering3::Gt),
            ("=", Ordering3::Eq),
        ];
        let (op, rest) = ops
            .into_iter()
            .find_map(|(p, op)| s.strip_prefix(p).map(|r| (op, r)))
            .unwrap_or((Ordering3::Eq, s));
        Self {
            op,
            loose: true,
            ..Self::equals(&super::value::parse_literal(rest).0)
        }
    }

    fn equals(want: &Value) -> Self {
        let pattern = match want {
            Value::Text(s) if s.contains(['*', '?']) => Some(s.to_lowercase().chars().collect()),
            _ => None,
        };
        Self {
            op: Ordering3::Eq,
            want: want.clone(),
            pattern,
            loose: false,
        }
    }

    fn matches(&self, v: &Value) -> bool {
        let same = match (&self.pattern, v) {
            (Some(p), Value::Text(s)) => wildcard(p, &s.to_lowercase().chars().collect::<Vec<_>>()),
            (Some(_), _) => false,
            (None, Value::Empty) => {
                matches!(&self.want, Value::Empty)
                    || matches!(&self.want, Value::Text(s) if s.is_empty())
            }
            (None, Value::Text(s)) if self.loose && matches!(self.want, Value::Num(_)) => {
                same(&super::value::parse_literal(s).0, &self.want)
            }
            (None, _) => same(v, &self.want),
        };
        let ordered =
            |f: fn(Ordering) -> bool| kind(v) == kind(&self.want) && f(v.compare(&self.want));
        match self.op {
            Ordering3::Eq => same,
            Ordering3::Ne => !same,
            Ordering3::Lt => ordered(Ordering::is_lt),
            Ordering3::Le => ordered(Ordering::is_le),
            Ordering3::Gt => ordered(Ordering::is_gt),
            Ordering3::Ge => ordered(Ordering::is_ge),
        }
    }
}

/// `*` matches any run and `?` any one character.
fn wildcard(p: &[char], s: &[char]) -> bool {
    let (mut i, mut j) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while j < s.len() {
        if i < p.len() && p[i] == '*' {
            star = Some((i, j));
            i += 1;
        } else if i < p.len() && (p[i] == '?' || p[i] == s[j]) {
            i += 1;
            j += 1;
        } else if let Some((si, sj)) = star {
            i = si + 1;
            j = sj + 1;
            star = Some((si, sj + 1));
        } else {
            return false;
        }
    }
    p[i..].iter().all(|c| *c == '*')
}

fn mean(ns: &[f64]) -> Res<f64> {
    if ns.is_empty() {
        Err(ErrorKind::Div0)
    } else {
        Ok(ns.iter().sum::<f64>() / ns.len() as f64)
    }
}

fn variance(ns: &[f64]) -> Res<f64> {
    if ns.len() < 2 {
        return Err(ErrorKind::Div0);
    }
    let m = mean(ns)?;
    Ok(ns.iter().map(|n| (n - m) * (n - m)).sum::<f64>() / (ns.len() - 1) as f64)
}

/// Few enough numbers to draw in a cell, keeping the highs and lows of long runs.
fn thin(ns: Vec<f64>) -> Vec<f64> {
    const PARTS: usize = 100;
    if ns.len() <= 2 * PARTS {
        return ns;
    }
    let mut out = Vec::with_capacity(2 * PARTS + 1);
    for part in ns.chunks(ns.len().div_ceil(PARTS)) {
        let at = |i: &usize, j: &usize| part[*i].total_cmp(&part[*j]);
        let lo = (0..part.len()).min_by(at).unwrap_or(0);
        let hi = (0..part.len()).max_by(at).unwrap_or(0);
        out.extend([part[lo.min(hi)], part[lo.max(hi)]]);
    }
    out.push(ns[ns.len() - 1]);
    out
}

fn sorted(mut ns: Vec<f64>) -> Vec<f64> {
    ns.sort_by(f64::total_cmp);
    ns
}

/// Clears binary noise before a floor or ceiling, so `FLOOR(0.3, 0.1)` is 0.3.
fn steps(n: f64, step: f64) -> f64 {
    let q = n / step;
    if (q - q.round()).abs() < 1e-9 {
        q.round()
    } else {
        q
    }
}

/// Rounds in one direction at `places` decimals.
fn round_toward(n: f64, places: f64, away: bool) -> f64 {
    let scale = 10f64.powi(places.clamp(-300.0, 300.0) as i32);
    let q = steps(n.abs() * scale, 1.0);
    n.signum() * if away { q.ceil() } else { q.floor() } / scale
}

fn civil(serial: f64) -> Res<(i64, i64, i64)> {
    date::civil(serial).ok_or(ErrorKind::Num)
}

/// The same day `months` later, or the month's last day when it is shorter.
fn add_months(serial: f64, months: i64) -> Res<f64> {
    let (y, m, d) = civil(serial)?;
    let m0 = y * 12 + m - 1 + months;
    let (y, m) = (m0.div_euclid(12), m0.rem_euclid(12) + 1);
    Ok(date::serial(y, m, d.min(date::days_in_month(y, m))))
}

fn check_len(n: usize) -> Res<()> {
    if n > MAX_TEXT { Err(BAD) } else { Ok(()) }
}

/// Which arguments take one value, so that a block there gives a block of results.
fn lifts(name: &str, i: usize) -> bool {
    match name {
        "ABS" | "SIGN" | "INT" | "ROUND" | "ROUNDUP" | "ROUNDDOWN" | "TRUNC" | "CEILING"
        | "FLOOR" | "MROUND" | "MOD" | "SQRT" | "POWER" | "EXP" | "LN" | "LOG" | "LOG10"
        | "SIN" | "COS" | "TAN" | "IF" | "IFS" | "SWITCH" | "IFERROR" | "IFNA" | "NOT"
        | "ISBLANK" | "ISNUMBER" | "ISTEXT" | "ISERROR" | "ISNA" | "ISEVEN" | "ISODD" | "LEFT"
        | "RIGHT" | "MID" | "LEN" | "UPPER" | "LOWER" | "PROPER" | "TRIM" | "SUBSTITUTE"
        | "REPT" | "FIND" | "SEARCH" | "EXACT" | "VALUE" | "TEXT" | "TEXTBEFORE" | "TEXTAFTER"
        | "DATE" | "YEAR" | "MONTH" | "DAY" | "HOUR" | "MINUTE" | "WEEKDAY" | "DAYS" | "EDATE"
        | "EOMONTH" | "QUARTER" | "ISOWEEKNUM" | "WEEKNUM" | "DATEDIF" | "DATEVALUE"
        | "YEARFRAC" | "WORKDAY" | "NETWORKDAYS" | "FX" | "MONEY" | "CURRENCY" => true,
        "VLOOKUP" | "HLOOKUP" | "XLOOKUP" | "MATCH" => i == 0,
        "COUNTIF" | "SUMIF" | "AVERAGEIF" => i == 1,
        "COUNTIFS" => i % 2 == 1,
        "SUMIFS" | "AVERAGEIFS" | "MINIFS" | "MAXIFS" => i > 0 && i.is_multiple_of(2),
        _ => false,
    }
}

/// Runs a function. One that takes single values runs once for each cell of a block given instead.
pub fn call(env: &Env<'_>, name: &str, args: &[Expr]) -> Res<Arg> {
    if (0..args.len()).any(|i| lifts(name, i)) {
        // Each argument is worked out once, here: `IF`s nested in `IF`s would double the work at
        // every level otherwise.
        let mut own: Vec<Expr> = args.to_vec();
        let mut blocks: Vec<Option<Rc<Grid>>> = vec![None; args.len()];
        for (i, e) in args.iter().enumerate() {
            let simple = matches!(
                e,
                Expr::Num(_) | Expr::Str(_) | Expr::Bool(_) | Expr::Missing | Expr::Done(_)
            );
            if simple || !lifts(name, i) {
                continue;
            }
            let arg = env.arg(e);
            match env.block(&arg) {
                Some(area) => blocks[i] = Some(area.grid(env)?),
                None if matches!(arg, Arg::Missing) => own[i] = Expr::Missing,
                None => own[i] = Expr::Done(env.scalar(&arg)),
            }
        }
        if blocks.iter().any(Option::is_some) {
            let filled = || blocks.iter().flatten();
            let cols = filled().map(|g| g.cols).max().unwrap_or(1);
            let rows = filled().map(|g| g.rows).max().unwrap_or(1);
            let grid = Grid::new(cols, rows, |c, r| {
                for (e, g) in own.iter_mut().zip(&blocks) {
                    if let Some(g) = g {
                        let (c, r) = (
                            if g.cols == 1 { 0 } else { c },
                            if g.rows == 1 { 0 } else { r },
                        );
                        *e = Expr::Done(g.at(c, r).cloned().unwrap_or(Value::Err(ErrorKind::NA)));
                    }
                }
                one(env, name, &own).unwrap_or_else(Value::Err)
            })?;
            return Ok(Arg::Array(Rc::new(grid)));
        }
        return one(env, name, &own).map(Arg::Val);
    }
    if let Some(out) = block(env, name, args) {
        return out;
    }
    one(env, name, args).map(Arg::Val)
}

/// Functions that give one value.
fn one(env: &Env<'_>, name: &str, args: &[Expr]) -> Res<Value> {
    let a = Args { env, args };
    let num = |n: f64| Ok(Value::num(n));
    let count = |n: usize| Ok(Value::Num(n as f64));
    let sum = |(ns, cur): (Vec<f64>, Option<Cur>)| Ok(Value::amount(ns.iter().sum(), cur));
    // Changes a number and keeps its currency.
    let keep = |v: Value, f: &dyn Fn(f64) -> f64| Ok(Value::amount(f(v.as_num()?), v.currency()));
    let text = |s: String| {
        check_len(s.len())?;
        Ok(Value::text(s))
    };
    match name {
        // Totals
        "SUM" => sum(a.amounts(0)?),
        "PRODUCT" => {
            let ns = a.nums(0)?;
            num(if ns.is_empty() {
                0.0
            } else {
                ns.iter().product()
            })
        }
        "AVERAGE" => {
            let (ns, cur) = a.amounts(0)?;
            Ok(Value::amount(mean(&ns)?, cur))
        }
        "MIN" | "MAX" => {
            let (ns, cur) = a.amounts(0)?;
            let pick = if name == "MIN" { f64::min } else { f64::max };
            Ok(Value::amount(
                ns.into_iter().reduce(pick).unwrap_or(0.0),
                cur,
            ))
        }
        "COUNT" => count(a.values(0).iter().filter(|v| v.number().is_some()).count()),
        "COUNTA" => count(a.values(0).len()),
        "COUNTBLANK" => {
            let r = a.area(0)?;
            let filled = r
                .filled(env)
                .filter(|(_, v)| !matches!(v, Value::Text(s) if s.is_empty()))
                .count();
            num(f64::from(r.cols()) * f64::from(r.rows()) - filled as f64)
        }
        "MEDIAN" => {
            let (ns, cur) = a.amounts(0)?;
            Ok(Value::amount(quantile(ns, 0.5)?, cur))
        }
        "MODE" => {
            let (ns, cur) = a.amounts(0)?;
            let tally = |n: f64| ns.iter().filter(|m| **m == n).count();
            let mut best: Option<(f64, usize)> = None;
            for &n in &ns {
                let c = tally(n);
                if c > best.map_or(1, |b| b.1) {
                    best = Some((n, c));
                }
            }
            best.map(|b| Value::amount(b.0, cur)).ok_or(ErrorKind::NA)
        }
        "SPARK" => Ok(Value::Spark(thin(a.nums(0)?).into())),
        "VAR" => num(variance(&a.nums(0)?)?),
        "STDEV" => {
            let (ns, cur) = a.amounts(0)?;
            Ok(Value::amount(variance(&ns)?.sqrt(), cur))
        }
        "STDEVP" => {
            let (ns, cur) = a.amounts(0)?;
            let m = mean(&ns)?;
            let v = ns.iter().map(|n| (n - m) * (n - m)).sum::<f64>() / ns.len() as f64;
            Ok(Value::amount(v.sqrt(), cur))
        }
        "GEOMEAN" => {
            let ns = a.nums(0)?;
            if ns.iter().any(|n| *n <= 0.0) {
                return Err(ErrorKind::Num);
            }
            num(mean(&ns.iter().map(|n| n.ln()).collect::<Vec<_>>())?.exp())
        }
        "PERCENTILE" | "QUARTILE" => {
            let first = Args {
                env,
                args: &args[..args.len().min(1)],
            };
            let (ns, cur) = first.amounts(0)?;
            let share = a.num(1)? / if name == "QUARTILE" { 4.0 } else { 1.0 };
            Ok(Value::amount(quantile(ns, share)?, cur))
        }
        "CORREL" => {
            let (x, y) = (a.area(0)?, a.area(1)?);
            if x.shape() != y.shape() {
                return Err(ErrorKind::NA);
            }
            let pairs: Vec<(f64, f64)> = x
                .filled(env)
                .filter_map(|((c, r), v)| Some((v.number()?, y.get(env, c, r).number()?)))
                .collect();
            let mx = mean(&pairs.iter().map(|p| p.0).collect::<Vec<_>>())?;
            let my = mean(&pairs.iter().map(|p| p.1).collect::<Vec<_>>())?;
            let (mut xy, mut xx, mut yy) = (0.0, 0.0, 0.0);
            for (x, y) in pairs {
                xy += (x - mx) * (y - my);
                xx += (x - mx) * (x - mx);
                yy += (y - my) * (y - my);
            }
            if xx == 0.0 || yy == 0.0 {
                return Err(ErrorKind::Div0);
            }
            num(xy / (xx * yy).sqrt())
        }
        "COUNTUNIQUE" => count(a.values(0).iter().map(key).collect::<BTreeSet<_>>().len()),
        "SUBTOTAL" => {
            let which = a.int(0)?;
            let mut ns = Vec::new();
            let mut cur = None;
            let mut filled = 0;
            for i in 1..a.len() {
                let area = a.area(i)?;
                let top = match &area {
                    Area::Range(r) => Some(r.min.row),
                    Area::Grid(_) => None,
                };
                for ((_, r), v) in area.filled(env) {
                    if top.is_some_and(|t| env.hidden.contains(t + r)) {
                        continue;
                    }
                    filled += 1;
                    match v {
                        Value::Err(e) => return Err(*e),
                        v => {
                            if let Some(n) = v.number() {
                                ns.push(n);
                                cur = shared(cur, v.currency())?;
                            }
                        }
                    }
                }
            }
            let out = match which % 100 {
                1 => mean(&ns)?,
                2 => return count(ns.len()),
                3 => return count(filled),
                4 => ns.into_iter().reduce(f64::max).unwrap_or(0.0),
                5 => ns.into_iter().reduce(f64::min).unwrap_or(0.0),
                6 => ns.iter().product(),
                9 => ns.iter().sum(),
                _ => return Err(BAD),
            };
            Ok(Value::amount(out, cur))
        }
        "LARGE" | "SMALL" => {
            let r = Args {
                env,
                args: &args[..args.len().min(1)],
            };
            let (ns, cur) = r.amounts(0)?;
            let mut ns = sorted(ns);
            if name == "LARGE" {
                ns.reverse();
            }
            let i = a.int(1)?;
            if i < 1 {
                Err(ErrorKind::Num)
            } else {
                ns.get(i as usize - 1)
                    .map(|n| Value::amount(*n, cur))
                    .ok_or(ErrorKind::Num)
            }
        }
        "RANK" => {
            let n = a.num(0)?;
            let ascending = a.num_or(2, 0.0)? != 0.0;
            let r = Args {
                env,
                args: args.get(1..2).ok_or(BAD)?,
            };
            let ns = r.amounts(0)?.0;
            if !ns.contains(&n) {
                return Err(ErrorKind::NA);
            }
            count(
                1 + ns
                    .iter()
                    .filter(|m| if ascending { **m < n } else { **m > n })
                    .count(),
            )
        }
        "SUMPRODUCT" => {
            let areas: Vec<Area> = (0..a.len()).map(|i| a.area(i)).collect::<Res<_>>()?;
            let first = areas.first().ok_or(BAD)?;
            if areas.iter().any(|r| r.shape() != first.shape()) {
                return Err(BAD);
            }
            let mut sum = 0.0;
            let mut cur = None;
            for ((c, r), _) in first.filled(env) {
                let mut product = 1.0;
                let mut of = None;
                for area in &areas {
                    product *= match area.get(env, c, r) {
                        Value::Num(n) => n,
                        Value::Money(n, c) => {
                            of = shared(of, Some(c))?;
                            n
                        }
                        // `(A1:A9="x")*B1:B9` is a common way to add up what matches.
                        Value::Bool(b) => f64::from(u8::from(b)),
                        Value::Err(e) => return Err(e),
                        _ => 0.0,
                    };
                }
                if product != 0.0 {
                    cur = shared(cur, of)?;
                }
                sum += product;
            }
            Ok(Value::amount(sum, cur))
        }

        // Conditional totals
        "COUNTIF" if a.len() == 2 => count(a.matching(0)?.len()),
        "COUNTIFS" => count(a.matching(0)?.len()),
        "SUMIF" | "AVERAGEIF" if matches!(a.len(), 2 | 3) => {
            let target = a.area(if a.len() == 3 { 2 } else { 0 })?;
            let hits = Args {
                env,
                args: &args[..2],
            }
            .matching(0)?;
            let (ns, cur) = a.nums_at(&target, hits)?;
            Ok(Value::amount(
                if name == "SUMIF" {
                    ns.iter().sum()
                } else {
                    mean(&ns)?
                },
                cur,
            ))
        }
        "SUMIFS" => sum(a.matched_nums(a.area(0)?, 1)?),
        "AVERAGEIFS" | "MINIFS" | "MAXIFS" => {
            let (ns, cur) = a.matched_nums(a.area(0)?, 1)?;
            let n = match name {
                "AVERAGEIFS" => mean(&ns)?,
                "MINIFS" => ns.into_iter().reduce(f64::min).unwrap_or(0.0),
                _ => ns.into_iter().reduce(f64::max).unwrap_or(0.0),
            };
            Ok(Value::amount(n, cur))
        }

        // Arithmetic
        "ABS" => keep(a.val(0)?, &f64::abs),
        "SIGN" => {
            let n = a.num(0)?;
            num(if n == 0.0 { 0.0 } else { n.signum() })
        }
        "INT" => keep(a.val(0)?, &|n| steps(n, 1.0).floor()),
        "ROUND" => {
            let places = a.num_or(1, 0.0)?.clamp(-300.0, 300.0) as i32;
            keep(a.val(0)?, &|n| round_half_up(n, places))
        }
        "ROUNDUP" | "ROUNDDOWN" | "TRUNC" => {
            let places = a.num_or(1, 0.0)?;
            keep(a.val(0)?, &|n| round_toward(n, places, name == "ROUNDUP"))
        }
        "MROUND" => {
            let step = a.num(1)?.abs();
            keep(a.val(0)?, &|n| {
                if step == 0.0 {
                    0.0
                } else {
                    round_half_up(steps(n, step), 0) * step
                }
            })
        }
        "CEILING" | "FLOOR" => {
            let step = a.num_or(1, 1.0)?.abs();
            keep(a.val(0)?, &|n| {
                if step == 0.0 {
                    return 0.0;
                }
                let q = steps(n, step);
                let q = if name == "CEILING" {
                    q.ceil()
                } else {
                    q.floor()
                };
                q * step
            })
        }
        "MOD" => {
            let (n, d) = (a.num(0)?, a.num(1)?);
            if d == 0.0 {
                Err(ErrorKind::Div0)
            } else {
                num(n - d * (n / d).floor())
            }
        }
        "SQRT" => num(a.num(0)?.sqrt()),
        "POWER" => num(a.num(0)?.powf(a.num(1)?)),
        "EXP" => num(a.num(0)?.exp()),
        "LN" => num(a.num(0)?.ln()),
        "LOG10" => num(a.num(0)?.log10()),
        "LOG" => {
            let base = a.num_or(1, 10.0)?;
            num(if base == 10.0 {
                a.num(0)?.log10()
            } else {
                a.num(0)?.ln() / base.ln()
            })
        }
        "PI" => num(std::f64::consts::PI),
        "SIN" => num(a.num(0)?.sin()),
        "COS" => num(a.num(0)?.cos()),
        "TAN" => num(a.num(0)?.tan()),
        "RAND" => num(random(env)),
        "RANDBETWEEN" => {
            let (lo, hi) = (a.num(0)?.ceil(), a.num(1)?.floor());
            if lo > hi {
                Err(ErrorKind::Num)
            } else {
                num(lo + (random(env) * (hi - lo + 1.0)).floor())
            }
        }

        // Logic
        "IF" => {
            let branch = if a.val(0)?.as_bool()? { 1 } else { 2 };
            if branch == 2 && a.len() < 3 {
                Ok(Value::Bool(false))
            } else {
                zero_if_empty(a.raw(branch)?)
            }
        }
        "IFS" => {
            for i in (0..a.len()).step_by(2) {
                if a.val(i)?.as_bool()? {
                    return zero_if_empty(a.raw(i + 1)?);
                }
            }
            Err(ErrorKind::NA)
        }
        "SWITCH" => {
            let v = a.val(0)?;
            let mut i = 1;
            while i + 1 < a.len() {
                if same(&a.val(i)?, &v) {
                    return a.raw(i + 1);
                }
                i += 2;
            }
            if i < a.len() {
                a.raw(i)
            } else {
                Err(ErrorKind::NA)
            }
        }
        "AND" => Ok(Value::Bool(a.bools()?.into_iter().all(|b| b))),
        "OR" => Ok(Value::Bool(a.bools()?.into_iter().any(|b| b))),
        "XOR" => Ok(Value::Bool(
            a.bools()?.into_iter().filter(|b| *b).count() % 2 == 1,
        )),
        "NOT" => Ok(Value::Bool(!a.val(0)?.as_bool()?)),
        "IFERROR" => match a.raw(0)? {
            Value::Err(_) => a.raw(1),
            v => zero_if_empty(v),
        },
        "IFNA" => match a.raw(0)? {
            Value::Err(ErrorKind::NA) => a.raw(1),
            v => zero_if_empty(v),
        },
        "ISBLANK" => Ok(Value::Bool(a.raw(0)? == Value::Empty)),
        "ISNUMBER" => Ok(Value::Bool(a.raw(0)?.number().is_some())),
        "ISTEXT" => Ok(Value::Bool(matches!(a.raw(0)?, Value::Text(_)))),
        "ISNA" => Ok(Value::Bool(a.raw(0)? == Value::Err(ErrorKind::NA))),
        "ISEVEN" => Ok(Value::Bool(a.num(0)?.trunc() % 2.0 == 0.0)),
        "ISODD" => Ok(Value::Bool(a.num(0)?.trunc() % 2.0 != 0.0)),
        "ISERROR" => Ok(Value::Bool(matches!(a.raw(0)?, Value::Err(_)))),

        // Lookup
        "VLOOKUP" | "HLOOKUP" => {
            let vertical = name == "VLOOKUP";
            let (want, r, index) = (a.val(0)?, a.area(1)?, a.int(2)?);
            let approx = if a.has(3) { a.val(3)?.as_bool()? } else { true };
            let span = if vertical { r.cols() } else { r.rows() };
            if index < 1 {
                return Err(BAD);
            }
            if index > i64::from(span) {
                return Err(ErrorKind::Ref);
            }
            let k = index as u32 - 1;
            let keys = match &r {
                Area::Range(r) if vertical => Area::Range(Rect::new(
                    r.min,
                    super::refs::Pos::new(r.min.col, r.max.row),
                )),
                Area::Range(r) => Area::Range(Rect::new(
                    r.min,
                    super::refs::Pos::new(r.max.col, r.min.row),
                )),
                Area::Grid(g) => Area::Grid(Rc::new(if vertical {
                    Grid::new(1, g.rows, |_, r| g.get(0, r))?
                } else {
                    Grid::new(g.cols, 1, |c, _| g.get(c, 0))?
                })),
            };
            let i = a.position(&want, &keys, approx)?;
            zero_if_empty(if vertical {
                r.get(env, k, i)
            } else {
                r.get(env, i, k)
            })
        }
        "XLOOKUP" => {
            let (keys, results) = (a.area(1)?, a.area(2)?);
            if keys.shape() != results.shape() {
                return Err(BAD);
            }
            match a.position(&a.val(0)?, &keys, false) {
                Ok(i) => {
                    let (c, r) = if keys.cols() == 1 { (0, i) } else { (i, 0) };
                    zero_if_empty(results.get(env, c, r))
                }
                Err(_) if a.has(3) => a.raw(3),
                Err(e) => Err(e),
            }
        }
        "MATCH" => {
            let (want, r) = (a.val(0)?, a.area(1)?);
            let kind = a.num_or(2, 1.0)?;
            if kind >= 0.0 {
                return num(f64::from(a.position(&want, &r, kind > 0.0)?) + 1.0);
            }
            // Descending data: the last value not less than it.
            let last = r
                .filled(env)
                .take_while(|(_, v)| v.compare(&want).is_ge())
                .last();
            let ((c, r), _) = last.ok_or(ErrorKind::NA)?;
            num(f64::from(c + r) + 1.0)
        }
        "INDEX" => {
            let r = a.area(0)?;
            let (row, col) = if a.has(2) || r.rows() > 1 {
                (a.int(1)?, if a.has(2) { a.int(2)? } else { 1 })
            } else {
                (1, a.int(1)?)
            };
            if row < 1 || col < 1 || row > i64::from(r.rows()) || col > i64::from(r.cols()) {
                return Err(ErrorKind::Ref);
            }
            zero_if_empty(r.get(env, col as u32 - 1, row as u32 - 1))
        }
        "CHOOSE" => {
            let i = a.int(0)?;
            if i < 1 || i as usize >= a.len() {
                Err(BAD)
            } else {
                a.raw(i as usize)
            }
        }
        "ROW" => num(f64::from(if a.has(0) {
            a.range(0)?.min.row
        } else {
            env.at.row
        }) + 1.0),
        "COLUMN" => num(f64::from(if a.has(0) {
            a.range(0)?.min.col
        } else {
            env.at.col
        }) + 1.0),
        "ROWS" => num(f64::from(a.area(0)?.rows())),
        "COLUMNS" => num(f64::from(a.area(0)?.cols())),

        // Text
        "CONCAT" | "CONCATENATE" => {
            let mut out = String::new();
            for v in a.values(0) {
                out.push_str(&v.as_text()?);
                check_len(out.len())?;
            }
            text(out)
        }
        "TEXTJOIN" => {
            let (sep, skip) = (a.text(0)?, a.val(1)?.as_bool()?);
            let parts: Vec<String> = a
                .values(2)
                .iter()
                .map(|v| v.as_text().map(|s| s.to_string()))
                .collect::<Res<_>>()?;
            text(
                parts
                    .into_iter()
                    .filter(|p| !skip || !p.is_empty())
                    .collect::<Vec<_>>()
                    .join(&sep),
            )
        }
        "LEFT" | "RIGHT" => {
            let s: Vec<char> = a.text(0)?.chars().collect();
            let n = if a.has(1) { a.int(1)? } else { 1 };
            let n = usize::try_from(n).map_err(|_| BAD)?.min(s.len());
            text(
                if name == "LEFT" {
                    &s[..n]
                } else {
                    &s[s.len() - n..]
                }
                .iter()
                .collect(),
            )
        }
        "MID" => {
            let (start, n) = (a.int(1)?, a.int(2)?);
            if start < 1 || n < 0 {
                return Err(BAD);
            }
            text(
                a.text(0)?
                    .chars()
                    .skip(start as usize - 1)
                    .take(n as usize)
                    .collect(),
            )
        }
        "LEN" => count(a.text(0)?.chars().count()),
        "UPPER" => text(a.text(0)?.to_uppercase()),
        "LOWER" => text(a.text(0)?.to_lowercase()),
        "PROPER" => {
            let mut out = String::new();
            let mut start = true;
            for c in a.text(0)?.chars() {
                if start {
                    out.extend(c.to_uppercase());
                } else {
                    out.extend(c.to_lowercase());
                }
                start = !c.is_alphabetic();
            }
            text(out)
        }
        "TRIM" => text(a.text(0)?.split_whitespace().collect::<Vec<_>>().join(" ")),
        "SUBSTITUTE" => {
            let (s, from, to) = (a.text(0)?, a.text(1)?, a.text(2)?);
            if from.is_empty() {
                return text(s);
            }
            check_len(s.len() + s.matches(&from).count().saturating_mul(to.len()))?;
            text(s.replace(&from, &to))
        }
        "REPT" => {
            let (s, n) = (a.text(0)?, usize::try_from(a.int(1)?).map_err(|_| BAD)?);
            check_len(s.len().saturating_mul(n))?;
            text(s.repeat(n))
        }
        "FIND" | "SEARCH" => {
            let fold = |s: String| {
                if name == "SEARCH" {
                    s.to_lowercase()
                } else {
                    s
                }
            };
            let (what, s) = (fold(a.text(0)?), fold(a.text(1)?));
            let start = if a.has(2) { a.int(2)? } else { 1 };
            if start < 1 {
                return Err(BAD);
            }
            let skip = start as usize - 1;
            let rest: String = s.chars().skip(skip).collect();
            let at = rest.find(&what).ok_or(BAD)?;
            count(skip + rest[..at].chars().count() + 1)
        }
        "EXACT" => Ok(Value::Bool(a.text(0)? == a.text(1)?)),
        "TEXTBEFORE" | "TEXTAFTER" => {
            let (s, sep) = (a.text(0)?, a.text(1)?);
            // Which separator: 1 is the first, -1 the last.
            let nth = if a.has(2) { a.int(2)? } else { 1 };
            let skip = (nth.unsigned_abs() as usize).checked_sub(1).ok_or(BAD)?;
            let at = if nth > 0 {
                s.match_indices(&*sep).nth(skip)
            } else {
                s.rmatch_indices(&*sep).nth(skip)
            };
            let (at, _) = at.ok_or(ErrorKind::NA)?;
            text(if name == "TEXTBEFORE" {
                s[..at].to_string()
            } else {
                s[at + sep.len()..].to_string()
            })
        }
        "VALUE" => {
            let v = a.val(0)?;
            Ok(Value::amount(
                v.as_num()?,
                match &v {
                    Value::Text(s) => super::value::parse_literal(s).0.currency(),
                    v => v.currency(),
                },
            ))
        }
        "TEXT" => {
            let v = a.val(0)?;
            let pat = a.text(1)?;
            match v.as_num() {
                Ok(n) => text(format_pattern(n, &pat)),
                Err(_) => text(v.as_text()?.to_string()),
            }
        }

        // Dates
        "TODAY" => num(env.now.floor()),
        "NOW" => num(env.now),
        "DATE" => {
            let (y, m, d) = (a.int(0)?, a.int(1)?, a.int(2)?);
            let y = if (0..1900).contains(&y) { y + 1900 } else { y };
            if y.abs() > 9999 || m.abs() > 120_000 {
                return Err(ErrorKind::Num);
            }
            let s = date::serial(y, m, d);
            civil(s)?;
            num(s)
        }
        "YEAR" => num(civil(a.num(0)?)?.0 as f64),
        "MONTH" => num(civil(a.num(0)?)?.1 as f64),
        "DAY" => num(civil(a.num(0)?)?.2 as f64),
        "HOUR" => num((a.num(0)?.rem_euclid(1.0) * 24.0 + 1e-9).floor()),
        "MINUTE" => num((a.num(0)?.rem_euclid(1.0) * 1440.0 + 1e-6).floor() % 60.0),
        "WEEKDAY" => {
            let day = date::weekday(a.num(0)?);
            match a.num_or(1, 1.0)? as i64 {
                1 => num((day + 1) as f64),
                2 => num(((day + 6) % 7 + 1) as f64),
                3 => num(((day + 6) % 7) as f64),
                _ => Err(ErrorKind::Num),
            }
        }
        "DATEVALUE" => num(a.num(0)?.floor()),
        "QUARTER" => num(((civil(a.num(0)?)?.1 + 2) / 3) as f64),
        "WEEKNUM" => {
            let n = a.num(0)?.floor();
            let first = date::serial(civil(n)?.0, 1, 1);
            num(((n - first + date::weekday(first) as f64) / 7.0).floor() + 1.0)
        }
        "ISOWEEKNUM" => {
            let n = a.num(0)?.floor();
            // The week belongs to the year its Thursday is in.
            let thursday = n - ((date::weekday(n) + 6) % 7) as f64 + 3.0;
            let first = date::serial(civil(thursday)?.0, 1, 1);
            num(((thursday - first) / 7.0).floor() + 1.0)
        }
        "YEARFRAC" => {
            let (s, e) = (a.num(0)?, a.num(1)?);
            num((e - s).abs() / 365.25)
        }
        "DATEDIF" => {
            let (s, e) = (a.num(0)?.floor(), a.num(1)?.floor());
            if e < s {
                return Err(ErrorKind::Num);
            }
            let ((y0, m0, d0), (y1, m1, d1)) = (civil(s)?, civil(e)?);
            let months = (y1 - y0) * 12 + m1 - m0 - i64::from(d1 < d0);
            match a.text(2)?.to_ascii_lowercase().as_str() {
                "d" => num(e - s),
                "m" => num(months as f64),
                "y" => num((months / 12) as f64),
                "ym" => num((months % 12) as f64),
                "md" => num(e - add_months(s, months)?),
                _ => Err(ErrorKind::Num),
            }
        }
        "WORKDAY" => {
            let (mut at, n) = (a.num(0)?.floor(), a.int(1)?);
            if n.abs() > 100_000 {
                return Err(ErrorKind::Num);
            }
            let mut left = n.abs();
            while left > 0 {
                at += n.signum() as f64;
                left -= i64::from(!matches!(date::weekday(at), 0 | 6));
            }
            num(at)
        }
        "DAYS" => num(a.num(0)?.floor() - a.num(1)?.floor()),
        "EDATE" => num(add_months(a.num(0)?, a.int(1)?)?),
        "EOMONTH" => {
            let (y, m, _) = civil(add_months(a.num(0)?, a.int(1)?)?)?;
            num(date::serial(y, m + 1, 0))
        }
        "NETWORKDAYS" => {
            let (s, e) = (a.num(0)?.floor(), a.num(1)?.floor());
            let (lo, hi) = (s.min(e), s.max(e));
            civil(lo)?;
            civil(hi)?;
            let days = hi - lo + 1.0;
            let weeks = (days / 7.0).floor();
            let rest = (0..(days - weeks * 7.0) as i64)
                .filter(|i| !matches!(date::weekday(lo + *i as f64), 0 | 6))
                .count();
            num((weeks * 5.0 + rest as f64) * if s > e { -1.0 } else { 1.0 })
        }

        // Currencies
        "MONEY" => {
            let (v, cur) = (a.val(0)?, a.cur(1)?);
            if v.currency().is_some_and(|c| c != cur) {
                // That takes a rate: `FX`.
                return Err(ErrorKind::Currency);
            }
            Ok(Value::amount(v.as_num()?, Some(cur)))
        }
        "CURRENCY" => match a.val(0)?.currency() {
            Some(c) => text(c.code().into()),
            None => text(String::new()),
        },
        "FX" => {
            let from = a.val(0)?;
            let to = a.cur(1)?;
            let on = a.num(2)?;
            let find = |c| env.world.rates.find(c, to, on).ok_or(ErrorKind::Rate);
            match from {
                Value::Money(n, c) => Ok(Value::amount(n * find(c)?.rate, Some(to))),
                Value::Empty => Ok(Value::Empty),
                _ => num(find(a.cur(0)?)?.rate),
            }
        }
        "SUMIN" => {
            let to = a.cur(0)?;
            let amounts = a.area(1)?;
            let dates = if a.has(2) { Some(a.dates(2)?) } else { None };
            if a.has(2) {
                let (d, m) = (a.area(2)?.shape(), amounts.shape());
                if d != (1, 1) && d != m {
                    return Err(BAD);
                }
            }
            let mut sum = 0.0;
            for ((c, r), v) in amounts.filled(env) {
                match v {
                    Value::Err(e) => return Err(*e),
                    // Nothing says which currency it's in, and guessing would hide a mistake.
                    Value::Num(n) if *n != 0.0 => return Err(ErrorKind::Currency),
                    Value::Money(n, cur) if *cur == to || *n == 0.0 => sum += n,
                    Value::Money(n, cur) => {
                        let on = dates.as_ref().ok_or(ErrorKind::Rate)?(c, r)?;
                        let rate = env.world.rates.find(*cur, to, on).ok_or(ErrorKind::Rate)?;
                        sum += n * rate.rate;
                    }
                    _ => {}
                }
            }
            Ok(Value::amount(sum, Some(to)))
        }

        // Money over time
        "PMT" | "IPMT" | "PPMT" => {
            let shift = usize::from(name != "PMT");
            let (rate, n) = (a.num(0)?, a.num(1 + shift)?);
            let present = a.val(2 + shift)?;
            let (pv, fv) = (present.as_num()?, a.num_or(3 + shift, 0.0)?);
            if n == 0.0 {
                return Err(ErrorKind::Num);
            }
            let g = (1.0 + rate).powf(n);
            let payment = if rate == 0.0 {
                -(pv + fv) / n
            } else {
                -rate * (pv * g + fv) / (g - 1.0)
            };
            let out = if name == "PMT" {
                payment
            } else {
                let k = a.num(1)?;
                if k < 1.0 || k > n {
                    return Err(ErrorKind::Num);
                }
                // What's still owed when this period starts.
                let g = (1.0 + rate).powf(k - 1.0);
                let owed = if rate == 0.0 {
                    pv + payment * (k - 1.0)
                } else {
                    pv * g + payment * (g - 1.0) / rate
                };
                let interest = -owed * rate;
                if name == "IPMT" {
                    interest
                } else {
                    payment - interest
                }
            };
            Ok(Value::amount(out, present.currency()))
        }
        "FV" => {
            let (rate, n, pmt, pv) = (a.num(0)?, a.num(1)?, a.num(2)?, a.num_or(3, 0.0)?);
            let cur = a.val(2)?.currency();
            let out = if rate == 0.0 {
                -(pv + pmt * n)
            } else {
                let g = (1.0 + rate).powf(n);
                -(pv * g + pmt * (g - 1.0) / rate)
            };
            Ok(Value::amount(out, cur))
        }
        "PV" => {
            let (rate, n, pmt, fv) = (a.num(0)?, a.num(1)?, a.num(2)?, a.num_or(3, 0.0)?);
            let cur = a.val(2)?.currency();
            let out = if rate == 0.0 {
                -(fv + pmt * n)
            } else {
                let g = (1.0 + rate).powf(n);
                -(fv + pmt * (g - 1.0) / rate) / g
            };
            Ok(Value::amount(out, cur))
        }
        "NPV" => {
            let rate = a.num(0)?;
            if rate == -1.0 {
                return Err(ErrorKind::Div0);
            }
            let (ns, cur) = a.amounts(1)?;
            let sum = ns
                .iter()
                .enumerate()
                .map(|(i, n)| n / (1.0 + rate).powi(i as i32 + 1))
                .sum();
            Ok(Value::amount(sum, cur))
        }
        "NPER" => {
            let (rate, pmt, pv, fv) = (a.num(0)?, a.num(1)?, a.num(2)?, a.num_or(3, 0.0)?);
            if rate == 0.0 {
                if pmt == 0.0 {
                    return Err(ErrorKind::Num);
                }
                return num(-(pv + fv) / pmt);
            }
            num(((pmt - fv * rate) / (pmt + pv * rate)).ln() / (1.0 + rate).ln())
        }
        "RATE" => {
            let (n, pmt, pv, fv) = (a.num(0)?, a.num(1)?, a.num(2)?, a.num_or(3, 0.0)?);
            num(root(0.1, |rate| {
                if rate.abs() < 1e-12 {
                    return pv + pmt * n + fv;
                }
                let g = (1.0 + rate).powf(n);
                pv * g + pmt * (g - 1.0) / rate + fv
            })?)
        }
        "IRR" => {
            let first = Args {
                env,
                args: &args[..args.len().min(1)],
            };
            let ns = first.amounts(0)?.0;
            let flows: Vec<(f64, f64)> =
                ns.iter().enumerate().map(|(i, n)| (i as f64, *n)).collect();
            num(returns(&flows, a.num_or(1, 0.1)?)?)
        }
        "XIRR" | "XNPV" => {
            let at = usize::from(name == "XNPV");
            let (flows, dates) = (a.area(at)?, a.dates(at + 1)?);
            let mut cur = None;
            let mut dated = Vec::new();
            for ((c, r), v) in flows.filled(env) {
                if let Value::Err(e) = v {
                    return Err(*e);
                }
                if let Some(n) = v.number() {
                    cur = shared(cur, v.currency())?;
                    dated.push((dates(c, r)?, n));
                }
            }
            let start = dated.first().ok_or(ErrorKind::Num)?.0;
            let start = dated.iter().map(|f| f.0).fold(start, f64::min);
            let flows: Vec<(f64, f64)> = dated
                .iter()
                .map(|(d, n)| ((d - start) / 365.0, *n))
                .collect();
            if name == "XIRR" {
                num(returns(&flows, a.num_or(2, 0.1)?)?)
            } else {
                let rate = a.num(0)?;
                Ok(Value::amount(worth(&flows, rate), cur))
            }
        }
        // Known by name but called with the wrong number of arguments.
        "COUNTIF" | "SUMIF" | "AVERAGEIF" => Err(BAD),
        _ => Err(ErrorKind::Name),
    }
}

/// Functions that give a block of cells, or `None` for any other name.
fn block(env: &Env<'_>, name: &str, args: &[Expr]) -> Option<Res<Arg>> {
    let a = Args { env, args };
    let array = |g: Grid| {
        if g.rows == 0 || g.cols == 0 {
            Err(ErrorKind::NA)
        } else {
            Ok(Arg::Array(Rc::new(g)))
        }
    };
    matches!(
        name,
        "FILTER"
            | "UNIQUE"
            | "SORT"
            | "SORTBY"
            | "TAKE"
            | "DROP"
            | "TRANSPOSE"
            | "SEQUENCE"
            | "HSTACK"
            | "VSTACK"
            | "TEXTSPLIT"
            | "GROUPBY"
            | "LET"
    )
    .then(|| match name {
        "FILTER" => {
            let g = a.grid(0)?;
            let mut keep = vec![true; g.rows as usize];
            let mut otherwise = None;
            for i in 1..a.len() {
                let test = a.grid(i)?;
                if (test.cols, test.rows) != (1, g.rows) {
                    if i > 1 && i + 1 == a.len() {
                        otherwise = Some(a.raw(i)?);
                        break;
                    }
                    return Err(BAD);
                }
                for (k, v) in keep.iter_mut().zip(&test.cells) {
                    *k &= v.as_bool()?;
                }
            }
            let out = g.pick((0..g.rows).filter(|r| keep[*r as usize]));
            match otherwise {
                Some(v) if out.rows == 0 => Ok(Arg::Val(v)),
                _ => array(out),
            }
        }
        "UNIQUE" => {
            let g = a.grid(0)?;
            let mut seen = HashSet::new();
            let rows: Vec<u32> = (0..g.rows)
                .filter(|r| g.row(*r).iter().any(|v| *v != Value::Empty))
                .filter(|r| seen.insert(g.row(*r).iter().map(key).collect::<Vec<_>>()))
                .collect();
            array(g.pick(rows))
        }
        "SORT" => {
            let g = a.grid(0)?;
            let col = if a.has(1) { a.int(1)? } else { 1 };
            let col = u32::try_from(col - 1)
                .ok()
                .filter(|c| *c < g.cols)
                .ok_or(BAD)?;
            let down = a.num_or(2, 1.0)? < 0.0;
            array(g.pick(order(g.rows, down, |r| g.get(col, r))))
        }
        "SORTBY" => {
            let (g, by) = (a.grid(0)?, a.grid(1)?);
            if (by.cols, by.rows) != (1, g.rows) {
                return Err(BAD);
            }
            let down = a.num_or(2, 1.0)? < 0.0;
            array(g.pick(order(g.rows, down, |r| by.get(0, r))))
        }
        "TAKE" | "DROP" => {
            let g = a.grid(0)?;
            let span = |i: usize, len: u32| -> Res<std::ops::Range<u32>> {
                if !a.has(i) {
                    return Ok(0..len);
                }
                let n = a.int(i)?;
                let k = n.unsigned_abs().min(u64::from(len)) as u32;
                Ok(match (name == "TAKE", n >= 0) {
                    (true, true) => 0..k,
                    (true, false) => len - k..len,
                    (false, true) => k..len,
                    (false, false) => 0..len - k,
                })
            };
            let (rows, cols) = (span(1, g.rows)?, span(2, g.cols)?);
            array(Grid::new(cols.len() as u32, rows.len() as u32, |c, r| {
                g.get(cols.start + c, rows.start + r)
            })?)
        }
        "TRANSPOSE" => array(a.grid(0)?.transposed()),
        "SEQUENCE" => {
            let size = |i| -> Res<u32> {
                let n = if a.has(i) { a.int(i)? } else { 1 };
                u32::try_from(n)
                    .ok()
                    .filter(|n| *n > 0)
                    .ok_or(ErrorKind::Num)
            };
            let (rows, cols) = (size(0)?, size(1)?);
            let (start, step) = (a.num_or(2, 1.0)?, a.num_or(3, 1.0)?);
            array(Grid::new(cols, rows, |c, r| {
                Value::num(start + step * f64::from(r * cols + c))
            })?)
        }
        "HSTACK" | "VSTACK" => {
            let grids: Vec<Rc<Grid>> = (0..a.len()).map(|i| a.grid(i)).collect::<Res<_>>()?;
            let wide = name == "HSTACK";
            let grids: Vec<Grid> = grids
                .iter()
                .map(|g| if wide { g.transposed() } else { (**g).clone() })
                .collect();
            let cols = grids.iter().map(|g| g.cols).max().ok_or(BAD)?;
            let mut cells = Vec::new();
            for g in &grids {
                for r in 0..g.rows {
                    cells.extend(
                        (0..cols).map(|c| g.at(c, r).cloned().unwrap_or(Value::Err(ErrorKind::NA))),
                    );
                }
            }
            let out = Grid {
                cols,
                rows: cells.len() as u32 / cols,
                cells,
            };
            array(if wide { out.transposed() } else { out })
        }
        "TEXTSPLIT" => {
            let (s, sep) = (a.text(0)?, a.text(1)?);
            if sep.is_empty() {
                return Err(BAD);
            }
            let parts: Vec<Value> = s.split(&sep).map(Value::text).collect();
            array(Grid::column(parts).transposed())
        }
        "GROUPBY" => {
            let (keys, values) = (a.grid(0)?, a.grid(1)?);
            if values.rows != keys.rows || values.cols != 1 {
                return Err(BAD);
            }
            let how = match args.get(2) {
                Some(Expr::Column { name, .. }) => name.to_uppercase(),
                Some(_) => a.text(2)?.to_uppercase(),
                None => "SUM".into(),
            };
            let mut groups: BTreeMap<Vec<Key>, (u32, Vec<Value>)> = BTreeMap::new();
            for r in 0..keys.rows {
                let row = keys.row(r);
                if row.iter().all(|v| *v == Value::Empty) && values.get(0, r) == Value::Empty {
                    continue;
                }
                let at = row.iter().map(key).collect::<Vec<_>>();
                let group = groups.entry(at).or_insert_with(|| (r, Vec::new()));
                group.1.push(values.get(0, r));
            }
            let mut cells = Vec::new();
            for (first, vs) in groups.values() {
                cells.extend_from_slice(keys.row(*first));
                cells.push(total(&how, vs).unwrap_or_else(Value::Err));
            }
            array(Grid {
                cols: keys.cols + 1,
                rows: groups.len() as u32,
                cells,
            })
        }
        "LET" => {
            if a.len() < 3 || a.len().is_multiple_of(2) {
                return Err(BAD);
            }
            let depth = env.locals.borrow().len();
            let out = (|| {
                for pair in args[..args.len() - 1].chunks(2) {
                    let Expr::Column { name, this: false } = &pair[0] else {
                        return Err(ErrorKind::Name);
                    };
                    let value = env.arg(&pair[1]);
                    env.locals.borrow_mut().push((name.clone(), value));
                }
                Ok(env.arg(&args[args.len() - 1]))
            })();
            env.locals.borrow_mut().truncate(depth);
            out
        }
        _ => Err(ErrorKind::Name),
    })
}

/// Totals one group for `GROUPBY`.
fn total(how: &str, vs: &[Value]) -> Res<Value> {
    let mut ns = Vec::new();
    let mut cur = None;
    let mut filled = 0;
    for v in vs.iter().filter(|v| **v != Value::Empty) {
        filled += 1;
        if let Value::Err(e) = v {
            return Err(*e);
        }
        if let Some(n) = v.number() {
            ns.push(n);
            if how != "COUNT" && how != "COUNTA" {
                cur = shared(cur, v.currency())?;
            }
        }
    }
    Ok(match how {
        "SUM" => Value::amount(ns.iter().sum(), cur),
        "COUNT" => Value::Num(ns.len() as f64),
        "COUNTA" => Value::Num(f64::from(filled)),
        "AVERAGE" => Value::amount(mean(&ns)?, cur),
        "MIN" => Value::amount(ns.into_iter().reduce(f64::min).unwrap_or(0.0), cur),
        "MAX" => Value::amount(ns.into_iter().reduce(f64::max).unwrap_or(0.0), cur),
        _ => return Err(BAD),
    })
}

/// A value as something to look up by. Text ignores case.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Key {
    Empty,
    /// Bits that sort as the numbers do.
    Num(u64, Option<Cur>),
    Text(String),
    Bool(bool),
    Err(&'static str),
}

fn key(v: &Value) -> Key {
    let bits = |n: f64| {
        let b = (n + 0.0).to_bits();
        if b >> 63 == 1 { !b } else { b | 1 << 63 }
    };
    match v {
        Value::Empty => Key::Empty,
        Value::Num(n) => Key::Num(bits(*n), None),
        Value::Money(n, c) => Key::Num(bits(*n), Some(*c)),
        Value::Text(s) => Key::Text(s.to_lowercase()),
        Value::Bool(b) => Key::Bool(*b),
        Value::Err(e) => Key::Err(e.text()),
        Value::Spark(_) => Key::Text(super::value::display(v, Format::Auto, None)),
    }
}

/// Row numbers in the order of their values, empty ones last.
fn order(rows: u32, down: bool, get: impl Fn(u32) -> Value) -> Vec<u32> {
    let mut all: Vec<(u32, Value)> = (0..rows).map(|r| (r, get(r))).collect();
    all.sort_by(|(_, a), (_, b)| {
        let empty = |v: &Value| *v == Value::Empty;
        empty(a)
            .cmp(&empty(b))
            .then_with(|| if down { b.compare(a) } else { a.compare(b) })
    });
    all.into_iter().map(|(r, _)| r).collect()
}

/// The value a share of the numbers are under, between two when it falls there.
fn quantile(ns: Vec<f64>, share: f64) -> Res<f64> {
    if ns.is_empty() || !(0.0..=1.0).contains(&share) {
        return Err(ErrorKind::Num);
    }
    let ns = sorted(ns);
    let at = share * (ns.len() - 1) as f64;
    let (lo, hi) = (at.floor() as usize, at.ceil() as usize);
    Ok(ns[lo] + (ns[hi] - ns[lo]) * (at - lo as f64))
}

/// Present value of flows at `(years, amount)`.
fn worth(flows: &[(f64, f64)], rate: f64) -> f64 {
    flows.iter().map(|(t, n)| n / (1.0 + rate).powf(*t)).sum()
}

/// The rate at which flows are worth nothing. There has to be money both in and out.
fn returns(flows: &[(f64, f64)], guess: f64) -> Res<f64> {
    if !flows.iter().any(|f| f.1 > 0.0) || !flows.iter().any(|f| f.1 < 0.0) {
        return Err(ErrorKind::Num);
    }
    root(guess, |rate| worth(flows, rate))
}

/// Finds a rate above -100% where `f` is zero: widens from the guess until the sign changes, then
/// halves the gap.
fn root(guess: f64, f: impl Fn(f64) -> f64) -> Res<f64> {
    let guess = guess.max(-0.9);
    let mut steps: Vec<f64> = (0..60).map(|i| -0.9999 + 0.02 * f64::from(i)).collect();
    steps.extend((0..60).map(|i| 0.2 * 1.25f64.powi(i)));
    steps.push(guess);
    steps.sort_by(f64::total_cmp);
    // The crossing nearest the guess.
    let found = steps
        .windows(2)
        .filter(|w| {
            let (a, b) = (f(w[0]), f(w[1]));
            a.is_finite() && b.is_finite() && (a <= 0.0) != (b <= 0.0)
        })
        .min_by(|a, b| (a[0] - guess).abs().total_cmp(&(b[0] - guess).abs()));
    let Some(&[mut lo, mut hi]) = found.map(|w| <&[f64; 2]>::try_from(w).expect("a pair")) else {
        return Err(ErrorKind::Num);
    };
    let low = f(lo) <= 0.0;
    for _ in 0..200 {
        let mid = (lo + hi) / 2.0;
        if (f(mid) <= 0.0) == low {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    Ok((lo + hi) / 2.0)
}

/// A formula that lands on an empty cell reads 0, as `=A1` does.
fn zero_if_empty(v: Value) -> Res<Value> {
    Ok(if v == Value::Empty {
        Value::Num(0.0)
    } else {
        v
    })
}

fn random(env: &Env<'_>) -> f64 {
    let mut x = env.seed.get() | 1;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    env.seed.set(x);
    (x >> 11) as f64 / (1u64 << 53) as f64
}

/// The common `TEXT` patterns: date codes, `0.00`, `#,##0`, a symbol, `%`, and a second and third
/// pattern after `;` for negative numbers and zero.
fn format_pattern(n: f64, pat: &str) -> String {
    let auto = |n: f64| display_in(&Value::Num(n), Format::Auto, None, &Locale::US);
    let parts: Vec<&str> = pat.split(';').collect();
    if n == 0.0 && parts.len() > 2 {
        return one_pattern(n, parts[2], auto);
    }
    if n < 0.0 && parts.len() > 1 {
        // Its own pattern says how negative looks.
        return one_pattern(-n, parts[1], auto);
    }
    one_pattern(n, parts[0], auto)
}

fn one_pattern(n: f64, pat: &str, auto: impl Fn(f64) -> String) -> String {
    let lower = pat.to_ascii_lowercase();
    if lower.contains(['y', 'd']) || lower.contains("mm") {
        return date::pattern(n, pat).unwrap_or_else(|| auto(n));
    }
    let Some(start) = pat.find(['0', '#']) else {
        return if pat.is_empty() {
            String::new()
        } else {
            auto(n)
        };
    };
    let end = pat.rfind(['0', '#']).map_or(start, |i| i + 1);
    let (prefix, digits, suffix) = (&pat[..start], &pat[start..end], &pat[end..]);
    let n = if suffix.contains('%') { n * 100.0 } else { n };
    // `#.##0,00` groups with points and has a decimal comma.
    let swapped = match (digits.rfind(','), digits.rfind('.')) {
        (Some(c), Some(p)) => c > p,
        (Some(c), None) => digits.len() - c != 4,
        _ => false,
    };
    let flip = |s: &str| -> String {
        s.chars()
            .map(|c| match c {
                ',' => '.',
                '.' => ',',
                c => c,
            })
            .collect()
    };
    let us = if swapped { flip(digits) } else { digits.into() };
    let (whole, frac) = us.split_once('.').unwrap_or((&us, ""));
    let mut s = grouped(n.abs(), frac.len());
    if !whole.contains(',') {
        s = s.replace(',', "");
    }
    while frac.ends_with('#')
        && s.contains('.')
        && s.ends_with('0')
        && s.len() - s.find('.').unwrap_or(0) - 1 > frac.matches('0').count()
    {
        s.pop();
    }
    let s = s.trim_end_matches('.');
    let min = whole.matches('0').count();
    let have = s
        .split('.')
        .next()
        .map_or(0, |w| w.bytes().filter(u8::is_ascii_digit).count());
    let pad = "0".repeat(min.saturating_sub(have));
    let sign = if n < 0.0 && s.bytes().any(|b| matches!(b, b'1'..=b'9')) {
        "-"
    } else {
        ""
    };
    let s = if swapped { flip(s) } else { s.to_string() };
    format!("{sign}{prefix}{pad}{s}{suffix}")
}
