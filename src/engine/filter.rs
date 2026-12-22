//! Tests on a column's cells: `> 100`, `EUR`, `!= paid`, `~ coffee`. They hide rows in the app and
//! pick them in the command line.

use std::cmp::Ordering;
use std::fmt;

use super::value::{Value, parse_literal};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Is,
    Not,
    Has,
    HasNot,
    More,
    AtLeast,
    Less,
    AtMost,
}

/// One test, or a list of values of which any will do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Filter {
    pub op: Op,
    pub values: Vec<String>,
}

/// Longest first, so `>=` isn't read as `>`.
const OPS: [(&str, Op); 11] = [
    ("!=", Op::Not),
    ("<>", Op::Not),
    (">=", Op::AtLeast),
    ("<=", Op::AtMost),
    ("!~", Op::HasNot),
    ("==", Op::Is),
    ("=", Op::Is),
    ("~", Op::Has),
    (">", Op::More),
    ("<", Op::Less),
    ("≥", Op::AtLeast),
];

impl Filter {
    pub fn is(value: &str) -> Self {
        Self {
            op: Op::Is,
            values: vec![value.into()],
        }
    }

    /// `> 100`, `USD`, or `one of: EUR | USD`.
    pub fn parse(s: &str) -> Self {
        let s = s.trim();
        let (op, rest) = OPS
            .iter()
            .find_map(|(sign, op)| s.strip_prefix(sign).map(|r| (*op, r)))
            .unwrap_or((Op::Is, s));
        let values = if matches!(op, Op::Is | Op::Not) && rest.contains(" | ") {
            rest.split(" | ").map(|v| v.trim().to_string()).collect()
        } else {
            vec![rest.trim().to_string()]
        };
        Self { op, values }
    }

    /// Splits `currency=USD` or `amount >= 10` into a column's name and the test on it.
    pub fn split(s: &str) -> Option<(&str, Self)> {
        let at = OPS.iter().filter_map(|(sign, _)| s.find(sign)).min()?;
        let name = s[..at].trim();
        (!name.is_empty()).then(|| (name, Self::parse(&s[at..])))
    }

    /// Whether a cell passes. `input` is its text as stored.
    pub fn passes(&self, value: &Value, input: &str) -> bool {
        let one = |want: &String| self.one(value, input, want);
        match self.op {
            Op::Not | Op::HasNot => self.values.iter().all(one),
            _ => self.values.iter().any(one),
        }
    }

    fn one(&self, value: &Value, input: &str, want: &str) -> bool {
        let shown = || match value {
            Value::Text(s) => s.to_lowercase(),
            Value::Err(e) => e.text().to_lowercase(),
            Value::Empty => String::new(),
            _ => input.to_lowercase(),
        };
        let wanted = parse_literal(want).0;
        let order = || -> Option<Ordering> {
            match (value.number(), wanted.number()) {
                (Some(a), Some(b)) => Some(Value::Num(a).compare(&Value::Num(b))),
                (None, None) if !matches!(value, Value::Empty | Value::Err(_)) => {
                    Some(shown().cmp(&want.to_lowercase()))
                }
                _ => None,
            }
        };
        let same = || match (value.number(), wanted.number()) {
            (Some(a), Some(b)) => Value::Num(a).compare(&Value::Num(b)).is_eq(),
            _ => shown() == want.to_lowercase() || input.eq_ignore_ascii_case(want),
        };
        match self.op {
            Op::Is => same(),
            Op::Not => !same(),
            Op::Has => shown().contains(&want.to_lowercase()),
            Op::HasNot => !shown().contains(&want.to_lowercase()),
            Op::More => order().is_some_and(Ordering::is_gt),
            Op::AtLeast => order().is_some_and(Ordering::is_ge),
            Op::Less => order().is_some_and(Ordering::is_lt),
            Op::AtMost => order().is_some_and(Ordering::is_le),
        }
    }
}

impl fmt::Display for Filter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sign = match self.op {
            Op::Is => "=",
            Op::Not => "!=",
            Op::Has => "~",
            Op::HasNot => "!~",
            Op::More => ">",
            Op::AtLeast => ">=",
            Op::Less => "<",
            Op::AtMost => "<=",
        };
        write!(f, "{sign} {}", self.values.join(" | "))
    }
}

impl serde::Serialize for Filter {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> serde::Deserialize<'de> for Filter {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(Self::parse(&String::deserialize(d)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tests_read_and_pick_cells() {
        let pass = |f: &str, input: &str| Filter::parse(f).passes(&parse_literal(input).0, input);
        assert!(pass("usd", "USD") && !pass("USD", "EUR"));
        assert!(pass("!= usd", "EUR") && !pass("!= USD | EUR", "EUR"));
        assert!(pass("= USD | EUR", "EUR"));
        assert!(pass(">= 100", "100.0") && !pass("> 100", "99") && !pass("> 100", "n/a"));
        assert!(pass("< 2026-03-01", "2026-02-28") && !pass("< 2026-03-01", ""));
        assert!(pass("~ COFFEE", "Best coffee") && pass("!~ tea", "Coffee"));
        assert!(pass("=", "") && !pass("=", "x") && pass("!=", "x"));
        let (name, f) = Filter::split("net amount >= 10").unwrap();
        assert_eq!((name, f.op, f.values), ("net amount", Op::AtLeast, vec!["10".to_string()]));
        assert_eq!(Filter::parse(&Filter::parse("a | b").to_string()).values.len(), 2);
    }
}
