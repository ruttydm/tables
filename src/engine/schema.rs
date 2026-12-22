//! What the columns of a data file hold: numbers and how they're written, dates, and which
//! currency an amount is in. Worked out from the headings and the cells, so a file needs no setup.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::date;
use super::money::{self, Cur};
use super::value::{self, Format, Value, parse_literal, split_amount};

/// Where the amounts in a column get their currency.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Money {
    #[default]
    None,
    Is(Cur),
    /// Each row names its own in this column.
    From(u32),
}

/// How a column writes its numbers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Digits {
    /// `1234.56`
    #[default]
    Plain,
    /// `1,234.56`
    Commas,
    /// `1.234,56`
    Points,
}

/// How a column writes its dates.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Days {
    #[default]
    Iso,
    /// `21/12/2026`, with the character between.
    DayFirst(char),
    MonthFirst(char),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Column {
    pub format: Format,
    pub money: Money,
    pub decimals: Option<u8>,
    pub digits: Digits,
    pub days: Days,
    pub hidden: bool,
    /// Chosen by a person rather than worked out.
    pub chosen: bool,
}

impl Column {
    /// The value of a cell as the file writes it. `currency` finds the row's own.
    pub fn read(&self, input: &str, currency: impl Fn(u32) -> Option<Cur>) -> (Value, Format) {
        let s = input.trim();
        if s.is_empty() {
            return if input.is_empty() {
                (Value::Empty, self.format)
            } else {
                (Value::text(input), Format::Auto)
            };
        }
        match self.format {
            Format::Text => return (Value::text(input), Format::Text),
            Format::Date | Format::DateTime => {
                if let Some(n) = self.days.read(s) {
                    return (Value::Num(n), self.format);
                }
                return (Value::text(input), Format::Auto);
            }
            _ => {}
        }
        let (own, digits) = match split_amount(s) {
            Some((neg, cur, d)) => (Some(cur), if neg { format!("-{d}") } else { d.to_string() }),
            None => (None, s.to_string()),
        };
        let (percent, digits) = match digits.strip_suffix('%') {
            Some(d) => (true, d.trim_end()),
            None => (false, digits.as_str()),
        };
        if let Some(n) = self.digits.read(digits) {
            if percent {
                return (Value::Num(n / 100.0), Format::Percent);
            }
            let cur = own.or(match self.money {
                Money::None => None,
                Money::Is(c) => Some(c),
                Money::From(col) => currency(col),
            });
            return match cur {
                Some(c) if self.format != Format::Percent => {
                    (Value::Money(n, c), or(self.format, Format::Currency))
                }
                _ => (Value::Num(n), self.format),
            };
        }
        // `03/04/2026` in a column that isn't dates could be read two ways, so it stays text.
        match parse_literal(input) {
            (v @ Value::Num(_), f @ (Format::Date | Format::DateTime))
                if Days::Iso.read(s).is_some() =>
            {
                (v, f)
            }
            (Value::Bool(b), f) => (Value::Bool(b), f),
            _ => (Value::text(input), Format::Auto),
        }
    }

    /// Stored text, such as `1234.56`, the way this column writes it.
    pub fn write(&self, input: &str) -> String {
        let (value, format) = parse_literal(input);
        match value {
            Value::Num(n) if matches!(format, Format::Date | Format::DateTime) => {
                self.days.write(n).unwrap_or_else(|| input.into())
            }
            Value::Num(_) if format == Format::Percent => self.digits.write(input),
            Value::Num(_) => self.digits.write(&input.replace(',', "")),
            _ => input.into(),
        }
    }
}

fn or(a: Format, b: Format) -> Format {
    if a == Format::Auto { b } else { a }
}

impl Digits {
    /// A number in this style. Parentheses and a minus at the end are negative, as banks write it.
    pub fn read(self, s: &str) -> Option<f64> {
        let (neg, s) = match s.strip_prefix('(').and_then(|s| s.strip_suffix(')')) {
            Some(s) => (true, s),
            None => match s.strip_prefix(['-', '−']).or_else(|| s.strip_suffix('-')) {
                Some(s) => (true, s),
                None => (false, s.strip_prefix('+').unwrap_or(s)),
            },
        };
        let s = s.trim();
        let digits = s.bytes().filter(u8::is_ascii_digit).count();
        let bare = digits == s.len();
        // Codes and account numbers.
        if bare && (digits > 15 || (digits > 1 && s.starts_with('0'))) {
            return None;
        }
        let n = match self {
            Self::Plain if s.contains(',') => None,
            Self::Plain | Self::Commas => value::parse_number(s),
            Self::Points => {
                let us: String = s
                    .chars()
                    .map(|c| match c {
                        '.' | ' ' | '\u{a0}' | '\u{202f}' | '\'' | '’' => ',',
                        ',' => '.',
                        c => c,
                    })
                    .collect();
                value::parse_number(&us)
            }
        }?;
        Some(if neg { -n } else { n })
    }

    /// `1234.56` in this style. New numbers aren't grouped: every reader takes them that way.
    pub fn write(self, plain: &str) -> String {
        match self {
            Self::Points => plain.replace('.', ","),
            _ => plain.into(),
        }
    }
}

impl Days {
    pub fn read(self, s: &str) -> Option<f64> {
        let (date_part, _) = s.split_at_checked(10).unwrap_or((s, ""));
        match self {
            Self::Iso => (date_part.len() == 10 && date_part.as_bytes()[4] == b'-')
                .then(|| date::parse(s))
                .flatten(),
            Self::DayFirst(sep) => date::parse_typed(&s.replace(sep, "/"), false),
            Self::MonthFirst(sep) => date::parse_typed(&s.replace(sep, "/"), true),
        }
    }

    fn write(self, serial: f64) -> Option<String> {
        match self {
            Self::Iso => Some(date::iso(serial)),
            Self::DayFirst(sep) => date::pattern(serial, &format!("dd{sep}mm{sep}yyyy")),
            Self::MonthFirst(sep) => date::pattern(serial, &format!("mm{sep}dd{sep}yyyy")),
        }
    }
}

/// Works out every column. `cell(row, col)` reads the data rows, without the headings.
/// `semicolons` says the file parts its cells with them, as programs do where the comma is a
/// decimal. `month_first` settles dates that could be read both ways.
pub fn infer<'a>(
    headings: &[String],
    rows: u32,
    cell: impl Fn(u32, u32) -> &'a str,
    semicolons: bool,
    month_first: bool,
) -> BTreeMap<u32, Column> {
    let mut out: BTreeMap<u32, Column> = (0..headings.len() as u32)
        .map(|c| {
            let cells: Vec<&str> = (0..rows)
                .map(|r| cell(r, c).trim())
                .filter(|s| !s.is_empty())
                .collect();
            (c, kind(&cells, semicolons, month_first))
        })
        .collect();

    // Columns that name a currency: by heading, or by holding nothing else.
    let codes: Vec<u32> = (0..headings.len() as u32)
        .filter(|c| {
            let mut filled = (0..rows)
                .map(|r| cell(r, *c).trim())
                .filter(|s| !s.is_empty());
            let named = money::is_currency_heading(&headings[*c as usize]);
            let mut any = false;
            let all = filled.all(|s| {
                any = true;
                Cur::new(s).is_some_and(|c| c.code() == s) || Cur::named(s).is_some()
            });
            named && any && all
        })
        .collect();
    for (c, column) in &mut out {
        let heading = &headings[*c as usize];
        // A column with nothing in it yet is what its heading says it will be.
        let empty = || (0..rows).all(|r| cell(r, *c).trim().is_empty());
        if !(column.number() || (*column == Column::default() && empty())) {
            continue;
        }
        column.money = if let Some(cur) = money::in_heading(heading) {
            Money::Is(cur)
        } else if money::is_amount(heading)
            && let Some(from) = nearest(heading, *c, headings, &codes)
        {
            Money::From(from)
        } else {
            Money::None
        };
    }
    for column in out.values_mut() {
        if matches!(column.format, Format::Number) {
            column.format = Format::Auto;
        }
    }
    out
}

impl Column {
    /// While inferring, `Number` marks a column of numbers.
    fn number(&self) -> bool {
        self.format == Format::Number
    }
}

/// Words for the row itself, so `transaction_currency` is what its plain amounts are in.
const OWN: &[&str] = &[
    "transaction",
    "account",
    "native",
    "local",
    "booking",
    "booked",
    "statement",
    "document",
    "doc",
    "invoice",
    "payment",
    "payout",
    "mutation",
];

/// Words for amounts in some other currency than the row's, which needs a column that says so.
const OTHER: &[&str] = &[
    "exchange",
    "exchanged",
    "converted",
    "target",
    "counter",
    "quote",
];

/// The currency column for an amount: `fee_currency` for `fee`, the plain `currency`, or the
/// row's own, `transaction_currency`.
fn nearest(heading: &str, at: u32, headings: &[String], codes: &[u32]) -> Option<u32> {
    let own = money::words(heading);
    let has = |list: &[&str]| own.iter().any(|w| list.contains(&w.as_str()));
    let rest = |c: u32| -> Vec<String> {
        money::words(&headings[c as usize])
            .into_iter()
            .filter(|w| !matches!(w.as_str(), "currency" | "ccy" | "code"))
            .collect()
    };
    codes
        .iter()
        .copied()
        .filter_map(|c| {
            let words = rest(c);
            let shared = words.iter().filter(|w| own.contains(w)).count();
            let plain = words.is_empty() && !has(OTHER);
            // A price is in the currency of the thing, which isn't always the account's.
            let row = words.iter().all(|w| OWN.contains(&w.as_str()))
                && !has(OTHER)
                && !has(&["price", "original"]);
            // One about something else, such as `target_currency`, isn't this amount's.
            (shared > 0 || plain || row).then_some((c, shared, plain))
        })
        .min_by_key(|(c, shared, plain)| (std::cmp::Reverse(*shared), !plain, c.abs_diff(at)))
        .map(|(c, ..)| c)
}

/// What most of a column's cells are. A stray `n/a` doesn't turn numbers into text.
fn kind(cells: &[&str], semicolons: bool, month_first: bool) -> Column {
    let mut column = Column::default();
    if cells.is_empty() {
        return column;
    }
    let most = |n: usize| n * 10 >= cells.len() * 8;
    let count = |f: &dyn Fn(&str) -> bool| cells.iter().filter(|s| f(s)).count();

    let code = |s: &str| s.len() > 1 && s.starts_with('0') && s.bytes().all(|b| b.is_ascii_digit());
    if cells.iter().any(|s| code(s)) {
        column.format = Format::Text;
        return column;
    }

    if most(count(&|s| Days::Iso.read(s).is_some())) {
        let timed = cells
            .iter()
            .any(|s| Days::Iso.read(s).is_some_and(|n| n.fract() != 0.0) || s.len() > 10);
        column.format = if timed {
            Format::DateTime
        } else {
            Format::Date
        };
        return column;
    }
    for sep in ['/', '.', '-'] {
        let day = Days::DayFirst(sep);
        let month = Days::MonthFirst(sep);
        let shaped = |s: &str| s.matches(sep).count() == 2;
        let (d, m) = (
            count(&|s| shaped(s) && day.read(s).is_some()),
            count(&|s| shaped(s) && month.read(s).is_some()),
        );
        if most(d.max(m)) {
            column.format = Format::Date;
            let day_wins = d > m || (d == m && (!month_first || sep != '/'));
            column.days = if day_wins { day } else { month };
            return column;
        }
    }

    let bare = |s: &str| -> String {
        let s = match split_amount(s) {
            Some((_, _, d)) => d,
            None => s,
        };
        s.trim_end_matches('%').trim().to_string()
    };
    let bares: Vec<String> = cells.iter().map(|s| bare(s)).collect();
    let reads = |d: Digits| bares.iter().filter(|s| d.read(s).is_some()).count();
    let (plain, commas, points) = (
        reads(Digits::Plain),
        reads(Digits::Commas),
        reads(Digits::Points),
    );
    let best = plain.max(commas).max(points);
    if !most(best) {
        return column;
    }
    column.digits = if plain == best {
        Digits::Plain
    } else if points > commas || (points == commas && semicolons) {
        Digits::Points
    } else {
        Digits::Commas
    };
    column.format = if cells.iter().all(|s| s.ends_with('%')) {
        Format::Percent
    } else {
        Format::Number
    };
    column
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look(
        headings: &[&str],
        rows: &[&[&'static str]],
        semicolons: bool,
    ) -> BTreeMap<u32, Column> {
        let headings: Vec<String> = headings.iter().map(|s| s.to_string()).collect();
        infer(
            &headings,
            rows.len() as u32,
            |r, c| rows[r as usize][c as usize],
            semicolons,
            false,
        )
    }

    #[test]
    fn amounts_find_their_currency() {
        let c = look(
            &[
                "currency",
                "price",
                "quantity",
                "market_value_eur",
                "fx_rate",
                "fee",
                "fee_currency",
            ],
            &[
                &["USD", "4.7", "2", "8.1", "1.08", "1", "EUR"],
                &["GBP", "5", "1", "6", "0.84", "2", "USD"],
            ],
            false,
        );
        assert_eq!(c[&1].money, Money::From(0));
        assert_eq!(c[&2].money, Money::None);
        assert_eq!(c[&3].money, Money::Is(Cur::EUR));
        assert_eq!(c[&4].money, Money::None);
        assert_eq!(c[&5].money, Money::From(6));
    }

    #[test]
    fn a_rows_own_currency_isnt_taken_for_another_amounts() {
        let from = |headings: &[&str]| -> Vec<Money> {
            let mut row = vec!["5"; headings.len()];
            for (i, h) in headings.iter().enumerate() {
                if money::is_currency_heading(h) {
                    row[i] = "USD";
                }
            }
            look(headings, &[&row], false)
                .values()
                .map(|c| c.money)
                .collect()
        };
        use Money::{From, None};
        assert_eq!(
            from(&[
                "transaction_currency",
                "original_currency",
                "signed_amount",
                "original_amount"
            ]),
            [None, None, From(0), From(1)]
        );
        assert_eq!(
            from(&[
                "currency",
                "account_currency",
                "amount",
                "exchange_to_amount"
            ]),
            [None, None, From(0), None]
        );
        assert_eq!(
            from(&["account_currency", "open_price", "target_currency", "fee"]),
            [None, None, None, From(0)]
        );
    }

    #[test]
    fn number_and_date_styles_are_told_apart() {
        let c = look(
            &["a", "b", "c", "d", "e", "f", "g"],
            &[
                &[
                    "1.234,56",
                    "1,234",
                    "0012",
                    "21/12/2026",
                    "2026-12-21",
                    "4111111111111111",
                    "12,5%",
                ],
                &[
                    "12,5",
                    "5,000",
                    "345",
                    "03/04/2026",
                    "2026-12-22",
                    "4222222222222222",
                    "3%",
                ],
            ],
            true,
        );
        assert_eq!(c[&0].digits, Digits::Points);
        assert_eq!(c[&1].digits, Digits::Points);
        assert_eq!(c[&2].format, Format::Text);
        assert_eq!(
            (c[&3].format, c[&3].days),
            (Format::Date, Days::DayFirst('/'))
        );
        assert_eq!(c[&4].format, Format::Date);
        assert_eq!(c[&5], Column::default());
        assert_eq!(c[&6].format, Format::Percent);
        let none = |_| None;
        assert_eq!(c[&0].read("1.234,56", none).0, Value::Num(1234.56));
        assert_eq!(
            c[&3].read("03/04/2026", none).0,
            Value::Num(date::serial(2026, 4, 3))
        );
        assert_eq!(
            c[&5].read("4111111111111111", none).0,
            Value::text("4111111111111111")
        );
        assert_eq!(c[&0].write("-7.5"), "-7,5");
        assert_eq!(c[&3].write("2026-04-03"), "03/04/2026");
    }

    #[test]
    fn a_stray_word_leaves_numbers_numbers() {
        let c = look(
            &["amount_usd"],
            &[&["1"], &["2"], &["n/a"], &["4"], &["5"], &["(6.50)"]],
            false,
        );
        let none = |_| None;
        assert_eq!(c[&0].read("2", none).0, Value::Money(2.0, Cur::USD));
        assert_eq!(c[&0].read("(6.50)", none).0, Value::Money(-6.5, Cur::USD));
        assert_eq!(c[&0].read("n/a", none).0, Value::text("n/a"));
    }
}
