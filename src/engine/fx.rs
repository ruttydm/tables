//! Exchange rates by day, and converting with them.
//!
//! Rates are kept as units per euro, as the European Central Bank publishes them. A conversion
//! uses the last rate on or before its own date, never a later one, and fails once that rate is
//! too old to trust.

use std::collections::BTreeMap;

use super::date;
use super::delimited;
use super::money::Cur;

/// Month-end tables are fine; a rate from last year isn't.
const OLDEST: i64 = 45;

/// Currencies held at a fixed rate to the dollar, which the ECB doesn't publish.
const DOLLAR_PEGS: &[(&str, f64)] = &[
    ("AED", 3.6725),
    ("SAR", 3.75),
    ("QAR", 3.64),
    ("OMR", 0.3845),
    ("BHD", 0.376),
    ("JOD", 0.709),
];
/// Currencies the euro replaced, or that are fixed to it.
const EURO_PEGS: &[(&str, f64)] = &[
    ("BAM", 1.95583),
    ("XOF", 655.957),
    ("XAF", 655.957),
    ("XPF", 119.331_742),
    ("CVE", 110.265),
];
/// What a euro was worth when it replaced them, and since when.
const REPLACED: &[(&str, f64, (i64, i64, i64))] = &[
    ("HRK", 7.5345, (2023, 1, 1)),
    ("BGN", 1.95583, (2026, 1, 1)),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rates {
    /// Units of the currency per euro, by day.
    by: BTreeMap<Cur, BTreeMap<i64, f64>>,
    /// Less trusted ones, for days the others say nothing about.
    behind: Option<Box<Rates>>,
}

/// One conversion rate and the day it is from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rate {
    /// Multiply by this.
    pub rate: f64,
    /// The older of the two days used, as a serial. The asked-for day for a fixed rate.
    pub day: i64,
}

impl Rates {
    pub fn is_empty(&self) -> bool {
        self.by.is_empty()
    }

    pub fn currencies(&self) -> impl Iterator<Item = (Cur, usize, i64, i64)> + '_ {
        let rest = self.behind.iter().flat_map(|b| {
            let new = |(c, _): &(&Cur, _)| !self.by.contains_key(c);
            b.by.iter().filter(new)
        });
        self.by.iter().chain(rest).filter_map(|(c, days)| {
            Some((
                *c,
                days.len(),
                *days.first_key_value()?.0,
                *days.last_key_value()?.0,
            ))
        })
    }

    pub fn insert(&mut self, cur: Cur, day: i64, per_euro: f64) {
        if per_euro.is_finite() && per_euro > 0.0 {
            self.by.entry(cur).or_default().insert(day, per_euro);
        }
    }

    /// Puts another table behind this one. A rate from it is used only where this one has none
    /// near enough, so a project's own rates give everyone the same answers, whatever else they
    /// have downloaded.
    pub fn fill_from(&mut self, other: &Self) {
        match &mut self.behind {
            _ if self.by.is_empty() => *self = other.clone(),
            Some(b) => b.fill_from(other),
            None => self.behind = Some(Box::new(other.clone())),
        }
    }

    fn near(&self, cur: Cur, day: i64) -> Option<(f64, i64)> {
        let own = self.by.get(&cur).and_then(|days| {
            let (at, rate) = days.range(..=day).next_back()?;
            (day - at <= OLDEST).then_some((*rate, *at))
        });
        own.or_else(|| self.behind.as_ref()?.near(cur, day))
    }

    fn per_euro(&self, cur: Cur, day: i64) -> Option<(f64, i64)> {
        if cur == Cur::EUR {
            return Some((1.0, day));
        }
        let fresh = |c: Cur| self.near(c, day);
        let code = cur.code();
        if let Some((_, rate, (y, m, d))) = REPLACED.iter().find(|(c, ..)| *c == code)
            && day >= date::serial(*y, *m, *d) as i64
        {
            return Some((*rate, day));
        }
        fresh(cur)
            .or_else(|| {
                let (_, rate) = EURO_PEGS.iter().find(|(c, _)| *c == code)?;
                Some((*rate, day))
            })
            .or_else(|| {
                let (_, peg) = DOLLAR_PEGS.iter().find(|(c, _)| *c == code)?;
                let (usd, at) = fresh(Cur::USD)?;
                Some((usd * peg, at))
            })
    }

    /// The rate from one currency to another on a day, given as a serial.
    pub fn find(&self, from: Cur, to: Cur, serial: f64) -> Option<Rate> {
        let day = serial.floor() as i64;
        if from == to {
            return Some(Rate { rate: 1.0, day });
        }
        let ((a, x), (b, y)) = (self.per_euro(from, day)?, self.per_euro(to, day)?);
        Some(Rate {
            rate: b / a,
            day: x.min(y),
        })
    }

    /// Reads a table with a date, a currency, and its units per euro on every line. Columns are
    /// found by their headings. A `rate` column alone is taken as units per euro.
    pub fn from_csv(text: &str) -> Result<Self, String> {
        let sep = [',', ';', '\t']
            .into_iter()
            .max_by_key(|s| text.lines().next().unwrap_or_default().matches(*s).count())
            .unwrap_or(',');
        let rows = delimited::read(text, sep);
        let head: Vec<String> = rows
            .first()
            .ok_or("The rate file is empty.")?
            .iter()
            .map(|h| h.trim().to_lowercase())
            .collect();
        let find = |names: &[&str]| names.iter().find_map(|n| head.iter().position(|h| h == n));
        let day = find(&["rate_date", "date", "day", "time_period"]);
        let cur = find(&["currency", "ccy", "quote", "code"]);
        let per_euro = find(&[
            "currency_units_per_eur",
            "units_per_eur",
            "per_eur",
            "rate",
            "obs_value",
        ]);
        let in_euro = find(&[
            "eur_per_unit",
            "eur_per_currency_unit",
            "rate_to_eur",
            "eur",
        ]);
        let mut out = Self::default();
        // The ECB's own table has a column for each currency.
        if let (None, Some(day)) = (cur, day) {
            for row in &rows[1..] {
                let Some(at) = row.get(day).and_then(|d| date::parse(d.trim())) else {
                    continue;
                };
                for (i, code) in head.iter().enumerate().filter(|(i, _)| *i != day) {
                    if let (Some(c), Some(Ok(n))) =
                        (Cur::known(code), row.get(i).map(|n| n.trim().parse()))
                    {
                        out.insert(c, at as i64, n);
                    }
                }
            }
            return if out.is_empty() {
                Err("No rates found under currency headings.".into())
            } else {
                Ok(out)
            };
        }
        let (Some(day), Some(cur)) = (day, cur) else {
            return Err("A rate file needs a date column and a currency column.".into());
        };
        let Some(value) = per_euro.or(in_euro) else {
            return Err("A rate file needs a units_per_eur or eur_per_unit column.".into());
        };
        for row in &rows[1..] {
            let cell = |i: usize| row.get(i).map_or("", |s| s.trim());
            if let (Some(at), Some(c), Ok(n)) = (
                date::parse(cell(day)),
                Cur::new(cell(cur)),
                cell(value).parse::<f64>(),
            ) {
                let n = if per_euro.is_some() { n } else { 1.0 / n };
                out.insert(c, at.floor() as i64, n);
            }
        }
        if out.is_empty() {
            return Err("No rates could be read from the rate file.".into());
        }
        Ok(out)
    }

    /// Reads the ECB's reference rate history: `<Cube time="…"><Cube currency="…" rate="…"/>`.
    pub fn from_ecb(xml: &str) -> Self {
        let mut out = Self::default();
        let mut day = None;
        for tag in xml.split('<').filter(|t| t.starts_with("Cube")) {
            let attr = |name: &str| {
                let (_, rest) = tag.split_once(&format!("{name}="))?;
                let quote = rest.chars().next()?;
                rest[1..].split(quote).next()
            };
            if let Some(d) = attr("time") {
                day = date::parse(d).map(|n| n as i64);
            } else if let (Some(day), Some(cur), Some(Ok(rate))) = (
                day,
                attr("currency").and_then(Cur::new),
                attr("rate").map(str::parse),
            ) {
                out.insert(cur, day, rate);
            }
        }
        out
    }

    /// The table as [`Rates::from_csv`] reads it back: a row for each day, a column for each
    /// currency.
    pub fn csv(&self) -> String {
        let mut days: BTreeMap<i64, BTreeMap<Cur, f64>> = BTreeMap::new();
        for (cur, by) in &self.by {
            for (day, rate) in by {
                days.entry(*day).or_default().insert(*cur, *rate);
            }
        }
        let mut out = String::from("date");
        for cur in self.by.keys() {
            out.push_str(&format!(",{cur}"));
        }
        for (day, rates) in days {
            out.push('\n');
            out.push_str(&date::iso(day as f64));
            for cur in self.by.keys() {
                out.push(',');
                if let Some(r) = rates.get(cur) {
                    out.push_str(&r.to_string());
                }
            }
        }
        out.push('\n');
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cur(c: &str) -> Cur {
        Cur::new(c).unwrap()
    }

    fn day(s: &str) -> f64 {
        date::parse(s).unwrap()
    }

    #[test]
    fn a_conversion_uses_the_last_rate_before_its_date() {
        let r = Rates::from_csv(
            "rate_date,currency,currency_units_per_eur\n2026-01-30,USD,1.2\n2026-02-02,USD,1.25\n",
        )
        .unwrap();
        let at = |d| r.find(Cur::USD, Cur::EUR, day(d));
        assert_eq!(at("2026-02-01").unwrap().rate, 1.0 / 1.2);
        assert_eq!(at("2026-02-03").unwrap().rate, 1.0 / 1.25);
        assert_eq!(at("2026-02-03").unwrap().day, day("2026-02-02") as i64);
        assert_eq!(at("2026-01-29"), None, "no looking ahead");
        assert_eq!(at("2026-05-01"), None, "too old");
        // Pegged to the dollar, and across two currencies.
        let aed = r.find(cur("AED"), Cur::EUR, day("2026-02-03")).unwrap();
        assert!((aed.rate - 1.0 / (1.25 * 3.6725)).abs() < 1e-12);
        let usd = r.find(cur("AED"), Cur::USD, day("2026-02-03")).unwrap();
        assert!((usd.rate - 1.0 / 3.6725).abs() < 1e-12);
        assert_eq!(r.find(cur("COP"), Cur::EUR, day("2026-02-03")), None);
        assert_eq!(
            r.find(cur("BGN"), Cur::EUR, day("2027-02-03"))
                .unwrap()
                .rate,
            1.0 / 1.95583
        );
    }

    #[test]
    fn a_projects_rates_come_before_newer_ones_from_elsewhere() {
        let mut own = Rates::from_csv("date,currency,per_eur\n2026-01-30,USD,1.2\n").unwrap();
        let ecb = "date,USD,GBP\n2026-02-05,1.3,0.8\n2026-06-01,1.4,0.9\n";
        own.fill_from(&Rates::from_csv(ecb).unwrap());
        let at = |c, d| own.find(Cur::EUR, cur(c), day(d)).map(|r| r.rate);
        assert_eq!(at("USD", "2026-02-10"), Some(1.2));
        assert_eq!(
            at("USD", "2026-06-02"),
            Some(1.4),
            "the project's is too old by then"
        );
        assert_eq!(at("GBP", "2026-02-10"), Some(0.8));
        assert_eq!(own.currencies().count(), 2);
    }

    #[test]
    fn rate_files_are_read_in_the_shapes_they_come_in() {
        let ecb = "<gesmes><Cube><Cube time=\"2026-12-18\"><Cube currency=\"USD\" rate=\"1.17\"/>\
            <Cube currency='JPY' rate='180.1'/></Cube></Cube></gesmes>";
        let a = Rates::from_ecb(ecb);
        assert_eq!(Rates::from_csv(&a.csv()).unwrap(), a);
        let wide = Rates::from_csv("Date,USD,JPY\n2026-12-18,1.17,180.1\n").unwrap();
        assert_eq!(wide, a);
        assert!(Rates::from_csv("a,b\n1,2\n").is_err());
    }
}
