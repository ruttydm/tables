//! How numbers, dates and amounts read where the person lives. What's stored never depends on it:
//! a cell typed as `1.234,56` is kept as `1234.56`, so a table opens the same everywhere.

use std::cell::Cell;
use std::sync::RwLock;

use super::money::Cur;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dates {
    /// `Dec 21, 2026`
    MonthFirst,
    /// `21 Dec 2026`
    DayFirst,
    /// `2026-12-21`
    Iso,
    /// `21/12/2026`
    Slashes,
    /// `12/21/2026`
    SlashesMonthFirst,
    /// `21.12.2026`
    Dots,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Locale {
    pub decimal: char,
    pub group: char,
    pub dates: Dates,
    pub clock24: bool,
    /// Whether `3/4` is 4 March.
    pub month_first: bool,
    /// Whether the symbol follows the amount: `12,50 €`.
    pub symbol_last: bool,
    /// What an amount without a currency is in, and what totals convert to.
    pub currency: Cur,
}

impl Locale {
    pub const US: Self = Self {
        decimal: '.',
        group: ',',
        dates: Dates::MonthFirst,
        clock24: false,
        month_first: true,
        symbol_last: false,
        currency: Cur::USD,
    };

    /// The usual look for a system locale such as `nl_BE.UTF-8`.
    pub fn from_name(name: &str) -> Option<Self> {
        let name = name.split(['.', '@']).next()?.replace('-', "_");
        let (lang, country) = name.split_once('_').unwrap_or((&name, ""));
        if lang.len() < 2 || matches!(lang, "C" | "POSIX") {
            return None;
        }
        let country = if country.is_empty() {
            match lang {
                "en" => "US".into(),
                "da" => "DK".into(),
                "sv" => "SE".into(),
                "cs" => "CZ".into(),
                "ja" => "JP".into(),
                "ko" => "KR".into(),
                "zh" => "CN".into(),
                "uk" => "UA".into(),
                other => other.to_ascii_uppercase(),
            }
        } else {
            country.rsplit('_').next()?.to_ascii_uppercase()
        };
        let c = country.as_str();
        let currency = match c {
            "US" | "PR" | "EC" | "SV" => "USD",
            "GB" => "GBP",
            "CH" | "LI" => "CHF",
            "JP" => "JPY",
            "AU" => "AUD",
            "CA" => "CAD",
            "NZ" => "NZD",
            "SE" => "SEK",
            "NO" => "NOK",
            "DK" => "DKK",
            "PL" => "PLN",
            "CZ" => "CZK",
            "HU" => "HUF",
            "RO" => "RON",
            "TR" => "TRY",
            "UA" => "UAH",
            "RU" => "RUB",
            "AE" => "AED",
            "SA" => "SAR",
            "IL" => "ILS",
            "IN" => "INR",
            "CN" => "CNY",
            "HK" => "HKD",
            "TW" => "TWD",
            "KR" => "KRW",
            "SG" => "SGD",
            "TH" => "THB",
            "ID" => "IDR",
            "MY" => "MYR",
            "PH" => "PHP",
            "VN" => "VND",
            "BR" => "BRL",
            "MX" => "MXN",
            "AR" => "ARS",
            "CL" => "CLP",
            "CO" => "COP",
            "ZA" => "ZAR",
            "NG" => "NGN",
            "EG" => "EGP",
            "IS" => "ISK",
            _ => "EUR",
        };
        let currency = Cur::new(currency)?;
        if c == "US" {
            return Some(Self::US);
        }
        // English keeps its number style wherever it's spoken, bar a few places.
        let point = matches!(
            c,
            "GB" | "IE"
                | "AU"
                | "NZ"
                | "CA"
                | "IN"
                | "SG"
                | "HK"
                | "MY"
                | "PH"
                | "TH"
                | "CN"
                | "TW"
                | "JP"
                | "KR"
                | "IL"
                | "AE"
                | "MX"
                | "NG"
                | "EG"
                | "MT"
                | "CY"
                | "SA"
                | "PK"
                | "KE"
        ) && !(c == "CA" && lang == "fr");
        let (decimal, group) = if matches!(c, "CH" | "LI") {
            ('.', '’')
        } else if point || lang == "en" && !matches!(c, "ZA") {
            ('.', ',')
        } else if matches!(
            c,
            "FR" | "CA"
                | "PL"
                | "CZ"
                | "SK"
                | "HU"
                | "SE"
                | "NO"
                | "FI"
                | "UA"
                | "RU"
                | "BG"
                | "ZA"
                | "EE"
                | "LV"
                | "LT"
                | "PT"
                | "LU"
        ) || lang == "fr"
        {
            (',', '\u{202f}')
        } else {
            (',', '.')
        };
        Some(Self {
            decimal,
            group,
            dates: if matches!(c, "CN" | "JP" | "KR" | "TW" | "HU" | "LT") {
                Dates::Iso
            } else {
                Dates::DayFirst
            },
            clock24: !matches!(
                c,
                "AU" | "NZ" | "CA" | "IN" | "PH" | "PK" | "EG" | "SA" | "MY"
            ) || lang == "fr",
            month_first: c == "PH",
            symbol_last: decimal == ','
                && !matches!(
                    c,
                    "NL" | "BE" | "BR" | "TR" | "ID" | "AT" | "DK" | "AR" | "CL" | "CO"
                )
                || (lang == "fr" && c == "BE"),
            currency,
        })
    }

    /// Sets the separators from a sample: `1,234.56`, `1.234,56`, `1 234,56` or `1’234.56`.
    pub fn numbers_like(&mut self, sample: &str) -> bool {
        let (decimal, group) = match sample.replace(['\u{202f}', '\u{a0}'], " ").as_str() {
            "1,234.56" => ('.', ','),
            "1.234,56" => (',', '.'),
            "1 234,56" => (',', '\u{202f}'),
            "1 234.56" => ('.', '\u{202f}'),
            "1’234.56" | "1'234.56" => ('.', '’'),
            _ => return false,
        };
        (self.decimal, self.group) = (decimal, group);
        if decimal == '.' {
            self.symbol_last = false;
        }
        true
    }

    /// Sets the date look from a sample of 21 December 2026.
    pub fn dates_like(&mut self, sample: &str) -> bool {
        let Some((_, dates)) = DATE_SAMPLES.iter().find(|(s, _)| *s == sample) else {
            return false;
        };
        self.dates = *dates;
        self.month_first = matches!(dates, Dates::MonthFirst | Dates::SlashesMonthFirst);
        true
    }

    pub fn number_sample(&self) -> String {
        format!("1{}234{}56", self.group, self.decimal).replace('\u{202f}', " ")
    }

    pub fn date_sample(&self) -> &'static str {
        DATE_SAMPLES
            .iter()
            .find(|(_, d)| *d == self.dates)
            .map_or("", |(s, _)| s)
    }

    /// Rewrites a number written as `1,234.56` in this look.
    pub fn number(&self, plain: &str) -> String {
        if (self.decimal, self.group) == ('.', ',') {
            return plain.into();
        }
        plain
            .chars()
            .map(|c| match c {
                '.' => self.decimal,
                ',' => self.group,
                c => c,
            })
            .collect()
    }

    /// Reads a number typed in this look as plain digits: `1.234,56` is `1234.56`. Grouping must
    /// be in threes, so a slip isn't read as another number.
    pub fn digits(&self, s: &str) -> Option<String> {
        let group = |c: char| {
            c == self.group
                || (matches!(self.group, '\u{202f}' | '’') && matches!(c, ' ' | '\u{a0}' | '\''))
        };
        let (whole, frac) = match s.split_once(self.decimal) {
            Some((w, f)) => (w, Some(f)),
            None => (s, None),
        };
        let parts: Vec<&str> = whole.split(group).collect();
        let digits = |p: &str| p.bytes().all(|b| b.is_ascii_digit());
        let grouped = parts.len() > 1;
        if !parts.iter().all(|p| digits(p))
            || (grouped
                && (parts[0].is_empty()
                    || parts[0].len() > 3
                    || parts[1..].iter().any(|p| p.len() != 3)))
            || frac.is_some_and(|f| !digits(f))
            || (whole.is_empty() && frac.is_none_or(str::is_empty))
        {
            return None;
        }
        let whole = parts.concat();
        Some(match frac {
            Some(f) if !f.is_empty() => {
                format!("{}.{f}", if whole.is_empty() { "0" } else { &whole })
            }
            _ => whole,
        })
    }
}

pub const NUMBER_SAMPLES: [&str; 5] = ["1,234.56", "1.234,56", "1 234,56", "1 234.56", "1’234.56"];

pub const DATE_SAMPLES: [(&str, Dates); 6] = [
    ("Dec 21, 2026", Dates::MonthFirst),
    ("21 Dec 2026", Dates::DayFirst),
    ("2026-12-21", Dates::Iso),
    ("21/12/2026", Dates::Slashes),
    ("12/21/2026", Dates::SlashesMonthFirst),
    ("21.12.2026", Dates::Dots),
];

static EVERYWHERE: RwLock<Locale> = RwLock::new(Locale::US);
thread_local! {
    static HERE: Cell<Option<Locale>> = const { Cell::new(None) };
}

/// The look in use. American until [`set`] is called.
pub fn current() -> Locale {
    HERE.get()
        .unwrap_or_else(|| *EVERYWHERE.read().unwrap_or_else(|e| e.into_inner()))
}

pub fn set(l: Locale) {
    *EVERYWHERE.write().unwrap_or_else(|e| e.into_inner()) = l;
}

/// Runs `f` with another look on this thread.
#[cfg(test)]
pub fn with<T>(l: Locale, f: impl FnOnce() -> T) -> T {
    let before = HERE.replace(Some(l));
    let out = f();
    HERE.set(before);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_locales_give_the_usual_look() {
        for (name, sample, currency) in [
            ("en_US.UTF-8", "1,234.56", "USD"),
            ("en_GB", "1,234.56", "GBP"),
            ("nl_BE.UTF-8", "1.234,56", "EUR"),
            ("de-DE", "1.234,56", "EUR"),
            ("fr_FR", "1 234,56", "EUR"),
            ("de_CH", "1’234.56", "CHF"),
            ("en_AE", "1,234.56", "AED"),
            ("sv", "1 234,56", "SEK"),
        ] {
            let l = Locale::from_name(name).unwrap();
            assert_eq!(
                (l.number_sample().as_str(), l.currency.code()),
                (sample, currency),
                "{name}"
            );
        }
        assert_eq!(Locale::from_name("C.UTF-8"), None);
    }

    #[test]
    fn typed_numbers_are_read_whole_or_not_at_all() {
        let eu = Locale::from_name("nl_BE").unwrap();
        for (typed, want) in [
            ("1.234,56", Some("1234.56")),
            ("1234,5", Some("1234.5")),
            ("1.234", Some("1234")),
            (",5", Some("0.5")),
            ("1.23", None),
            ("1,234.56", None),
            ("", None),
        ] {
            assert_eq!(eu.digits(typed).as_deref(), want, "{typed}");
        }
        assert_eq!(Locale::US.digits("1.234,56"), None);
        assert_eq!(
            Locale::from_name("fr_FR")
                .unwrap()
                .digits("1 234,5")
                .as_deref(),
            Some("1234.5")
        );
    }
}
