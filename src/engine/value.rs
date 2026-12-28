//! Cell values, what typed text means, and how values are written out.

use std::cmp::Ordering;
use std::rc::Rc;

use serde::{Deserialize, Serialize};

use super::date;
use super::locale::{self, Locale};
use super::money::{Cur, SYMBOLS};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    Div0,
    Value,
    Ref,
    Name,
    Num,
    NA,
    Circular,
    Parse,
    /// Amounts in different currencies were combined.
    Currency,
    Rate,
    Spill,
}

impl ErrorKind {
    pub const ALL: [Self; 11] = [
        Self::Div0,
        Self::Value,
        Self::Ref,
        Self::Name,
        Self::Num,
        Self::NA,
        Self::Circular,
        Self::Parse,
        Self::Currency,
        Self::Rate,
        Self::Spill,
    ];

    pub fn text(self) -> &'static str {
        match self {
            Self::Div0 => "#DIV/0!",
            Self::Value => "#VALUE!",
            Self::Ref => "#REF!",
            Self::Name => "#NAME?",
            Self::Num => "#NUM!",
            Self::NA => "#N/A",
            Self::Circular => "#CIRC!",
            Self::Parse => "#ERROR!",
            Self::Currency => "#CUR!",
            Self::Rate => "#RATE!",
            Self::Spill => "#SPILL!",
        }
    }

    pub fn explain(self) -> &'static str {
        match self {
            Self::Div0 => "This formula divides by zero.",
            Self::Value => "A value in this formula is the wrong type.",
            Self::Ref => "This formula refers to a cell or a table that isn’t there.",
            Self::Name => "This formula uses a name Tables doesn’t know.",
            Self::Num => "This formula’s result isn’t a valid number.",
            Self::NA => "No match was found.",
            Self::Circular => "This formula refers to itself.",
            Self::Parse => "This formula isn’t complete.",
            Self::Currency => "This mixes currencies. Convert them with SUMIN or FX.",
            Self::Rate => "There is no exchange rate for this currency and date.",
            Self::Spill => "There isn’t room below or beside this cell for its results.",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Empty,
    Num(f64),
    Money(f64, Cur),
    Text(Rc<str>),
    Bool(bool),
    Err(ErrorKind),
    /// Numbers drawn as a small line.
    Spark(Rc<[f64]>),
}

impl Value {
    pub fn text(s: impl Into<Rc<str>>) -> Self {
        Self::Text(s.into())
    }

    pub fn num(n: f64) -> Self {
        if n.is_finite() {
            Self::Num(n)
        } else {
            Self::Err(ErrorKind::Num)
        }
    }

    /// `n` in a currency, or a plain number without one.
    pub fn amount(n: f64, cur: Option<Cur>) -> Self {
        match cur {
            Some(cur) if n.is_finite() => Self::Money(n, cur),
            _ => Self::num(n),
        }
    }

    /// The number in a cell that holds one, whatever its currency.
    pub fn number(&self) -> Option<f64> {
        match self {
            Self::Num(n) | Self::Money(n, _) => Some(*n),
            _ => None,
        }
    }

    pub fn currency(&self) -> Option<Cur> {
        match self {
            Self::Money(_, c) => Some(*c),
            _ => None,
        }
    }

    pub fn as_num(&self) -> Result<f64, ErrorKind> {
        match self {
            Self::Empty => Ok(0.0),
            Self::Num(n) | Self::Money(n, _) => Ok(*n),
            Self::Bool(b) => Ok(f64::from(u8::from(*b))),
            Self::Err(e) => Err(*e),
            Self::Text(s) => parse_literal(s).0.number().ok_or(ErrorKind::Value),
            Self::Spark(_) => Err(ErrorKind::Value),
        }
    }

    pub fn as_bool(&self) -> Result<bool, ErrorKind> {
        match self {
            Self::Empty => Ok(false),
            Self::Num(n) | Self::Money(n, _) => Ok(*n != 0.0),
            Self::Bool(b) => Ok(*b),
            Self::Err(e) => Err(*e),
            Self::Text(s) if s.eq_ignore_ascii_case("true") => Ok(true),
            Self::Text(s) if s.eq_ignore_ascii_case("false") => Ok(false),
            Self::Text(_) | Self::Spark(_) => Err(ErrorKind::Value),
        }
    }

    pub fn as_text(&self) -> Result<Rc<str>, ErrorKind> {
        match self {
            Self::Empty => Ok("".into()),
            Self::Num(n) | Self::Money(n, _) => Ok(general(*n, 15).into()),
            Self::Bool(b) => Ok(if *b { "TRUE" } else { "FALSE" }.into()),
            Self::Text(s) => Ok(s.clone()),
            Self::Spark(ns) => Ok(blocks(ns).into()),
            Self::Err(e) => Err(*e),
        }
    }

    /// Spreadsheet order: numbers, then text (ignoring case), then booleans. An empty cell
    /// compares as the other side's zero.
    pub fn compare(&self, other: &Self) -> Ordering {
        let rank = |v: &Self| match v {
            Self::Num(_) | Self::Money(..) => 0,
            Self::Text(_) => 1,
            Self::Bool(_) => 2,
            Self::Spark(_) => 3,
            Self::Err(_) => 4,
            Self::Empty => 5,
        };
        if let (Some(a), Some(b)) = (self.number(), other.number()) {
            // 0.1 + 0.2 equals 0.3 to someone reading a table.
            return if (a - b).abs() <= a.abs().max(b.abs()) * 1e-15 {
                match (self.currency(), other.currency()) {
                    (Some(a), Some(b)) => a.cmp(&b),
                    _ => Ordering::Equal,
                }
            } else {
                a.total_cmp(&b)
            };
        }
        match (self, other) {
            (Self::Text(a), Self::Text(b)) => a.to_lowercase().cmp(&b.to_lowercase()),
            (Self::Bool(a), Self::Bool(b)) => a.cmp(b),
            (Self::Empty, Self::Empty) => Ordering::Equal,
            (Self::Empty, Self::Num(_) | Self::Money(..)) => {
                Self::amount(0.0, other.currency()).compare(other)
            }
            (Self::Empty, Self::Text(_)) => Self::text("").compare(other),
            (Self::Empty, Self::Bool(_)) => Self::Bool(false).compare(other),
            (_, Self::Empty) => other.compare(self).reverse(),
            _ => rank(self).cmp(&rank(other)),
        }
    }
}

/// How a number is shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Format {
    #[default]
    #[serde(alias = "auto")]
    Auto,
    #[serde(alias = "number")]
    Number,
    #[serde(alias = "currency")]
    Currency,
    #[serde(alias = "percent")]
    Percent,
    #[serde(alias = "date")]
    Date,
    #[serde(alias = "text")]
    Text,
    #[serde(alias = "datetime")]
    DateTime,
}

/// What stored text means: `$1,200` is an amount in dollars, `12%` is 0.12 as a percentage. Stored
/// text always uses a point for decimals; [`typed`] turns what a person types into it.
pub fn parse_literal(input: &str) -> (Value, Format) {
    let s = input.trim();
    if s.is_empty() {
        return (
            if input.is_empty() {
                Value::Empty
            } else {
                Value::text(input)
            },
            Format::Auto,
        );
    }
    if let Some(text) = input.strip_prefix('\'') {
        return (Value::text(text), Format::Auto);
    }
    if s.eq_ignore_ascii_case("true") || s.eq_ignore_ascii_case("false") {
        return (Value::Bool(s.eq_ignore_ascii_case("true")), Format::Auto);
    }
    if let Some((neg, cur, digits)) = split_amount(s) {
        if let Some(n) = parse_number(digits) {
            return (
                Value::Money(if neg { -n } else { n }, cur),
                Format::Currency,
            );
        }
        return (Value::text(input), Format::Auto);
    }
    let (neg, rest) = match s.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, s.strip_prefix('+').unwrap_or(s)),
    };
    let (percent, digits) = match rest.strip_suffix('%') {
        Some(d) => (true, d.trim_end()),
        _ => (false, rest),
    };
    // `0012` is a code, and turning it into 12 would lose it.
    let code = !percent
        && digits.len() > 1
        && digits.starts_with('0')
        && digits.bytes().all(|b| b.is_ascii_digit());
    if code {
        return (Value::text(input), Format::Auto);
    }
    if let Some(n) = parse_number(digits) {
        // More digits than a number holds: a card or account number.
        if digits.len() > 15 && digits.bytes().all(|b| b.is_ascii_digit()) {
            return (Value::text(input), Format::Auto);
        }
        let n = if neg { -n } else { n };
        let n = if percent { n / 100.0 } else { n };
        let format = match percent {
            true => Format::Percent,
            _ if digits.contains(',') => Format::Number,
            _ => Format::Auto,
        };
        return (Value::Num(n), format);
    }
    if let Some(serial) = date::parse(s) {
        return (Value::Num(serial), date::format_of(serial));
    }
    (Value::text(input), Format::Auto)
}

/// Splits `-€5`, `€ 5`, `5 €`, `EUR 5` or `5 EUR` into its sign, currency and digits.
pub fn split_amount(s: &str) -> Option<(bool, Cur, &str)> {
    let (neg, rest) = match s.strip_prefix(['-', '−']) {
        Some(rest) => (true, rest.trim_start()),
        None => (false, s.strip_prefix('+').unwrap_or(s)),
    };
    for (symbol, code) in SYMBOLS {
        let bare = rest
            .strip_prefix(symbol)
            .or_else(|| rest.strip_suffix(symbol));
        if let Some(digits) = bare {
            let digits = digits.trim();
            let (minus, digits) = match digits.strip_prefix(['-', '−']) {
                Some(d) if !neg => (true, d.trim_start()),
                _ => (neg, digits),
            };
            return digits
                .starts_with(|c: char| c.is_ascii_digit() || matches!(c, '.' | ','))
                .then_some((minus, Cur::new(code)?, digits));
        }
    }
    let letters = |c: char| c.is_ascii_uppercase();
    let (code, digits) = if rest.starts_with(letters) {
        rest.split_at(rest.find(|c| !letters(c))?)
    } else {
        let at = rest.rfind(|c| !letters(c))?;
        let at = at + rest[at..].chars().next()?.len_utf8();
        (&rest[at..], &rest[..at])
    };
    let digits = digits.trim();
    let (minus, digits) = match digits.strip_prefix('-') {
        Some(d) if !neg => (true, d),
        _ => (neg, digits),
    };
    digits
        .starts_with(|c: char| c.is_ascii_digit() || matches!(c, '.' | ','))
        .then_some(())?;
    Some((minus, Cur::known(code)?, digits))
}

/// Turns what a person typed, in their own number and date style, into the stored form:
/// `€ 1.234,56` becomes `€1,234.56`, and `21/12/2026` becomes `2026-12-21`.
pub fn typed(input: &str, l: &Locale) -> String {
    let s = input.trim();
    if s.is_empty() || input.starts_with(['=', '\'']) {
        return input.into();
    }
    if let Some((neg, cur, digits)) = split_amount(s) {
        let Some(digits) = l.digits(digits) else {
            return input.into();
        };
        let sign = if neg { "-" } else { "" };
        return match cur.symbol() {
            Some(symbol) => format!("{sign}{symbol}{digits}"),
            None => format!("{sign}{cur} {digits}"),
        };
    }
    let (sign, rest) = match s.strip_prefix(['-', '−']) {
        Some(rest) => ("-", rest),
        None => ("", s.strip_prefix('+').unwrap_or(s)),
    };
    let (percent, rest) = match rest.strip_suffix('%') {
        Some(d) => ("%", d.trim_end()),
        None => ("", rest),
    };
    if let Some(digits) = l.digits(rest) {
        let whole = digits.split('.').next().unwrap_or_default();
        // Grouping typed by hand is kept, as a wish to see it.
        let grouped = !rest.chars().all(|c| c.is_ascii_digit() || c == l.decimal);
        let digits = if grouped && percent.is_empty() {
            let frac = &digits[whole.len()..];
            format!("{}{frac}", group(whole))
        } else {
            digits
        };
        return format!("{sign}{digits}{percent}");
    }
    if let Some(serial) = date::parse_typed(s, l.month_first) {
        return date::iso(serial);
    }
    // `12.5` can only mean a decimal point, whatever the style. `1,234.56` typed where the comma
    // is the decimal could be a slip, so it stays text rather than a number 1000 times off.
    if (l.decimal, l.group) != ('.', ',') && rest.contains(',') && parse_number(rest).is_some() {
        return format!("'{input}");
    }
    input.into()
}

/// Stored text as the person would type it, to edit it.
pub fn untyped(input: &str, l: &Locale) -> String {
    if *l == Locale::US || input.starts_with(['=', '\'']) {
        return input.into();
    }
    let (value, format) = parse_literal(input);
    match (&value, format) {
        (Value::Num(n), Format::Date) if input.trim().len() == 10 => {
            date::display_in(*n, l).unwrap_or_else(|| input.into())
        }
        (Value::Num(_) | Value::Money(..), f) if !matches!(f, Format::Date | Format::DateTime) => {
            l.number(input.trim())
        }
        _ => input.into(),
    }
}

/// Digits with commas between the thousands.
fn group(whole: &str) -> String {
    let mut out = String::with_capacity(whole.len() + whole.len() / 3);
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// A plain or comma-grouped decimal. `1,2` and `inf` are not numbers.
pub fn parse_number(s: &str) -> Option<f64> {
    if !s.starts_with(|c: char| c.is_ascii_digit() || c == '.')
        || !s
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'.' | b',' | b'e' | b'E' | b'+' | b'-'))
    {
        return None;
    }
    let n: f64 = if s.contains(',') {
        let (whole, frac) = s.split_once('.').unwrap_or((s, ""));
        // `1.234,56` is written the other way round. Reading it as 1.23456 would be a silent lie.
        if frac.contains(',') {
            return None;
        }
        let mut groups = whole.split(',');
        let first = groups.next()?;
        if first.is_empty() || first.len() > 3 || groups.any(|g| g.len() != 3) {
            return None;
        }
        s.replace(',', "").parse().ok()?
    } else {
        s.parse().ok()?
    };
    n.is_finite().then_some(n)
}

/// The shortest reading of `n` in at most `digits` significant digits, hiding binary rounding
/// noise such as `0.30000000000000004`.
pub fn general(n: f64, digits: usize) -> String {
    if n == 0.0 {
        return "0".into();
    }
    let exp = n.abs().log10().floor() as i32;
    if !(-7..15).contains(&exp) {
        let s = format!("{n:.*e}", digits.min(6) - 1);
        let (mantissa, exp) = s.split_once('e').unwrap_or((&s, "0"));
        let mantissa = if mantissa.contains('.') {
            mantissa.trim_end_matches('0').trim_end_matches('.')
        } else {
            mantissa
        };
        return format!("{mantissa}E{exp}");
    }
    let places = (digits as i32 - 1 - exp).clamp(0, 15) as usize;
    let s = format!("{n:.places$}");
    let s = if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.')
    } else {
        &s
    };
    if s == "-0" { "0".into() } else { s.into() }
}

/// `n` with exactly `places` decimals and thousands separators. Halves round away from zero, as
/// spreadsheets do.
pub fn grouped(n: f64, places: usize) -> String {
    let s = format!("{:.places$}", round_half_up(n, places as i32).abs());
    let (whole, frac) = s.split_once('.').unwrap_or((&s, ""));
    let mut out = String::with_capacity(s.len() + whole.len() / 3 + 1);
    if n < 0.0 && s.bytes().any(|b| matches!(b, b'1'..=b'9')) {
        out.push('-');
    }
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    if !frac.is_empty() {
        out.push('.');
        out.push_str(frac);
    }
    out
}

/// Rounds halves away from zero at `places` decimals, treating `1.005` as the decimal it was
/// typed as rather than the binary fraction just below it.
pub fn round_half_up(n: f64, places: i32) -> f64 {
    let scale = 10f64.powi(places.abs());
    let scaled = if places >= 0 { n * scale } else { n / scale };
    if !scaled.is_finite() || scaled.abs() >= 1e15 {
        return n;
    }
    let nudged = scaled + scaled.signum() * scaled.abs().max(1.0) * 1e-15 * 2.0;
    let r = nudged.round();
    if places >= 0 { r / scale } else { r * scale }
}

/// How high each number is between the lowest, 0, and the highest, 1. Equal numbers are halfway.
pub fn heights(ns: &[f64]) -> Vec<f64> {
    let lo = ns.iter().copied().fold(f64::INFINITY, f64::min);
    let hi = ns.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    // Halved, since the distance between two numbers can be more than a number holds.
    let span = hi / 2.0 - lo / 2.0;
    ns.iter()
        .map(|n| {
            if span > 0.0 {
                (n / 2.0 - lo / 2.0) / span
            } else {
                0.5
            }
        })
        .collect()
}

/// A line of numbers where only text can go, such as a CSV file: `▁▃█`.
fn blocks(ns: &[f64]) -> String {
    const BLOCKS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
    (heights(ns).into_iter())
        .map(|h| BLOCKS[(h * 7.0).round() as usize])
        .collect()
}

/// How many digits an unformatted number shows: ten, or enough for the cents of a large one.
fn auto_digits(n: f64) -> usize {
    let whole = if n == 0.0 {
        1
    } else {
        (n.abs().log10().floor() as i32 + 1).max(1) as usize
    };
    (whole + 2).clamp(10, 15)
}

/// An amount with its currency, in the person's style.
fn money(n: f64, cur: Cur, decimals: Option<usize>, l: &Locale) -> String {
    let places = decimals.unwrap_or(cur.places());
    let mut s = grouped(n, places);
    // Coins with many decimals show the ones in use.
    if decimals.is_none() && places > 3 {
        while s.ends_with('0') && s.len() - s.find('.').unwrap_or(0) > 3 {
            s.pop();
        }
    }
    let (sign, s) = match s.strip_prefix('-') {
        Some(s) => ("-", s),
        None => ("", s.as_str()),
    };
    let s = l.number(s);
    match cur.symbol() {
        Some(symbol) if l.symbol_last => format!("{sign}{s} {symbol}"),
        Some(symbol) if l.decimal == ',' => format!("{sign}{symbol} {s}"),
        Some(symbol) => format!("{sign}{symbol}{s}"),
        None if l.symbol_last => format!("{sign}{s} {cur}"),
        None => format!("{sign}{cur} {s}"),
    }
}

/// The value as its cell shows it, in the person's style.
pub fn display(v: &Value, format: Format, decimals: Option<u8>) -> String {
    display_in(v, format, decimals, &locale::current())
}

pub fn display_in(v: &Value, format: Format, decimals: Option<u8>, l: &Locale) -> String {
    let n = match v {
        Value::Empty => return String::new(),
        Value::Money(n, cur) if matches!(format, Format::Auto | Format::Currency) => {
            return money(*n, *cur, decimals.map(usize::from), l);
        }
        Value::Num(n) | Value::Money(n, _) => *n,
        Value::Text(s) => return s.to_string(),
        Value::Bool(b) => return if *b { "TRUE" } else { "FALSE" }.into(),
        Value::Err(e) => return e.text().into(),
        Value::Spark(ns) => return blocks(ns),
    };
    let plain = match format {
        Format::Auto | Format::Text => match decimals {
            Some(d) => {
                let s = grouped(n, usize::from(d));
                s.replace(',', "")
            }
            None => general(n, auto_digits(n)),
        },
        // Typed `1,234.5` keeps its own decimals until the user picks a number of places.
        Format::Number => match decimals {
            Some(d) => grouped(n, usize::from(d)),
            None => {
                let g = general(n, 12);
                if g.contains('E') {
                    g
                } else {
                    grouped(n, g.split_once('.').map_or(0, |(_, f)| f.len().min(6)))
                }
            }
        },
        Format::Currency => return money(n, l.currency, decimals.map(usize::from), l),
        Format::Percent => {
            let p = n * 100.0;
            match decimals {
                Some(d) => format!("{}%", grouped(p, usize::from(d))),
                None => {
                    let r = round_half_up(p, 2);
                    format!("{}%", general(r, 12))
                }
            }
        }
        Format::Date | Format::DateTime => {
            return date::display_in(n, l).unwrap_or_else(|| l.number(&general(n, 10)));
        }
    };
    l.number(&plain)
}

/// The value with nothing left out and no style applied, for files and other programs.
pub fn plain(v: &Value, format: Format) -> String {
    match v {
        Value::Num(n) if matches!(format, Format::Date | Format::DateTime) => date::iso(*n),
        Value::Num(n) | Value::Money(n, _) => {
            let s = general(*n, 15);
            // Files hold plain digits, never `1.5E16`.
            if s.contains('E') { format!("{n}") } else { s }
        }
        _ => display_in(v, format, None, &Locale::US),
    }
}
