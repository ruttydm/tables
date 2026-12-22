//! Currencies: their codes, symbols and decimals. An amount keeps its currency through every
//! formula, so euros and dollars are never added up by accident.

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// A currency code of two to five letters or digits, such as `EUR` or `USDT`.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Cur([u8; 5]);

impl Cur {
    pub const EUR: Self = Self(*b"EUR\0\0");
    pub const USD: Self = Self(*b"USD\0\0");

    /// Any code of the right shape, known or not.
    pub fn new(code: &str) -> Option<Self> {
        let code = code.trim();
        if !(2..=5).contains(&code.len())
            || !code.bytes().all(|b| b.is_ascii_alphanumeric())
            || !code.as_bytes()[0].is_ascii_alphabetic()
        {
            return None;
        }
        let mut out = [0; 5];
        for (to, b) in out.iter_mut().zip(code.bytes()) {
            *to = b.to_ascii_uppercase();
        }
        Some(Self(out))
    }

    /// A code on the list of currencies in use, in capitals.
    pub fn known(code: &str) -> Option<Self> {
        let c = Self::new(code)?;
        CODES.split(' ').any(|k| k == c.code()).then_some(c)
    }

    /// A code or a symbol, as a person writes it: `EUR`, `eur`, `€`, `A$`.
    pub fn named(s: &str) -> Option<Self> {
        let s = s.trim();
        SYMBOLS
            .iter()
            .find(|(sym, _)| *sym == s)
            .and_then(|(_, code)| Self::new(code))
            .or_else(|| Self::known(s))
    }

    pub fn code(&self) -> &str {
        let n = self.0.iter().position(|b| *b == 0).unwrap_or(5);
        std::str::from_utf8(&self.0[..n]).expect("made from ASCII")
    }

    /// The symbol, where there is one that names only this currency.
    pub fn symbol(&self) -> Option<&'static str> {
        SYMBOLS
            .iter()
            .find(|(_, code)| *code == self.code())
            .map(|(s, _)| *s)
    }

    /// The decimals amounts are usually written with.
    pub fn places(&self) -> usize {
        match self.code() {
            "JPY" | "KRW" | "VND" | "CLP" | "ISK" | "UGX" | "XAF" | "XOF" | "PYG" => 0,
            "BHD" | "KWD" | "OMR" | "JOD" | "TND" => 3,
            "BTC" => 8,
            "ETH" | "BNB" | "ADA" | "SOL" | "XRP" | "DOT" | "LTC" => 6,
            _ => 2,
        }
    }
}

impl fmt::Display for Cur {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

impl fmt::Debug for Cur {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

impl Serialize for Cur {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.code())
    }
}

impl<'de> Deserialize<'de> for Cur {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        Self::new(&s).ok_or_else(|| serde::de::Error::custom(format!("{s:?} isn’t a currency")))
    }
}

/// Symbols by the currency they name. Longer ones come first, so `A$5` isn't read as `$5`.
pub const SYMBOLS: &[(&str, &str)] = &[
    ("HK$", "HKD"),
    ("NZ$", "NZD"),
    ("MX$", "MXN"),
    ("CN¥", "CNY"),
    ("A$", "AUD"),
    ("C$", "CAD"),
    ("S$", "SGD"),
    ("R$", "BRL"),
    ("€", "EUR"),
    ("$", "USD"),
    ("£", "GBP"),
    ("¥", "JPY"),
    ("₹", "INR"),
    ("₩", "KRW"),
    ("₽", "RUB"),
    ("₺", "TRY"),
    ("₪", "ILS"),
    ("฿", "THB"),
    ("₫", "VND"),
    ("₴", "UAH"),
    ("₦", "NGN"),
    ("₱", "PHP"),
    ("₿", "BTC"),
];

/// ISO 4217 codes in use, metals, and the crypto currencies people keep books in.
const CODES: &str = "AED AFN ALL AMD ANG AOA ARS AUD AWG AZN BAM BBD BDT BGN BHD BIF BMD BND BOB \
BRL BSD BTN BWP BYN BZD CAD CDF CHF CLP CNY CNH COP CRC CUP CVE CZK DJF DKK DOP DZD EGP ERN ETB EUR \
FJD FKP GBP GEL GHS GIP GMD GNF GTQ GYD HKD HNL HRK HTG HUF IDR ILS INR IQD IRR ISK JMD JOD JPY KES \
KGS KHR KMF KPW KRW KWD KYD KZT LAK LBP LKR LRD LSL LYD MAD MDL MGA MKD MMK MNT MOP MRU MUR MVR MWK \
MXN MYR MZN NAD NGN NIO NOK NPR NZD OMR PAB PEN PGK PHP PKR PLN PYG QAR RON RSD RUB RWF SAR SBD SCR \
SDG SEK SGD SHP SLE SOS SRD SSP STN SVC SYP SZL THB TJS TMT TND TOP TRY TTD TWD TZS UAH UGX USD UYU \
UZS VES VND VUV WST XAF XCD XOF XPF YER ZAR ZMW ZWL XAU XAG XPT XPD BTC ETH BNB ADA SOL XRP DOT LTC \
DOGE USDT USDC DAI MATIC AVAX LINK TRX XLM XMR BCH ATOM";

/// Codes that also turn up as column names or parts of them without meaning money.
const WORDS: &str = "ALL TOP CUP TRY MAD PEN GEL LAK SOS DOT LINK ATOM SOL ADA DAI MOP RON BAM COP";

/// The currency a column heading names: `amount_eur`, `EUR total`, `Price (€)`. Exchange rates,
/// counts and shares name currencies too, but aren't amounts of them.
pub fn in_heading(heading: &str) -> Option<Cur> {
    let words = words(heading);
    if words.iter().any(|w| NOT_MONEY.contains(&w.as_str())) {
        return None;
    }
    let code = |w: &String| {
        Cur::known(w).filter(|c| !WORDS.split(' ').any(|x| x == c.code()) || *w == c.code())
    };
    let found: Vec<Cur> = words
        .iter()
        .filter_map(code)
        .chain(
            SYMBOLS
                .iter()
                .filter(|(s, _)| heading.contains(s))
                .filter_map(|(_, c)| Cur::new(c))
                .take(1),
        )
        .collect();
    let first = *found.first()?;
    // `eur_usd` is a pair, not an amount.
    found.iter().all(|c| *c == first).then_some(first)
}

/// Words that make a number something other than an amount of money.
const NOT_MONEY: &[&str] = &[
    "rate",
    "rates",
    "fx",
    "per",
    "pct",
    "percent",
    "percentage",
    "ratio",
    "share",
    "weight",
    "count",
    "units",
    "unit",
    "quantity",
    "qty",
    "shares",
    "number",
    "nr",
    "no",
    "id",
    "year",
    "month",
    "day",
    "date",
    "rows",
    "multiple",
    "factor",
    "index",
    "rank",
    "score",
    "url",
    "source",
    "currency",
    "status",
    "note",
    "notes",
    "type",
    "method",
];

/// Words for amounts of money, which take their currency from a currency column.
const MONEY: &[&str] = &[
    "amount",
    "amounts",
    "price",
    "value",
    "balance",
    "fee",
    "fees",
    "total",
    "subtotal",
    "cost",
    "costs",
    "net",
    "gross",
    "revenue",
    "proceeds",
    "paid",
    "payment",
    "payout",
    "tax",
    "vat",
    "spend",
    "spent",
    "income",
    "expense",
    "expenses",
    "profit",
    "loss",
    "gain",
    "debit",
    "credit",
    "salary",
    "budget",
    "commission",
    "charge",
    "charges",
    "refund",
    "refunds",
    "refunded",
    "invoiced",
    "outstanding",
    "due",
    "worth",
    "earnings",
    "sales",
    "deposit",
    "withdrawal",
    "bedrag",
    "prijs",
    "saldo",
    "montant",
    "prix",
    "solde",
    "betrag",
    "preis",
    "importe",
    "precio",
];

pub fn is_amount(heading: &str) -> bool {
    let words = words(heading);
    words.iter().any(|w| MONEY.contains(&w.as_str()))
        && !words.iter().any(|w| NOT_MONEY.contains(&w.as_str()))
}

/// Whether a column says which currency its row is in.
pub fn is_currency_heading(heading: &str) -> bool {
    words(heading).iter().any(|w| {
        matches!(
            w.as_str(),
            "currency" | "ccy" | "valuta" | "devise" | "währung"
        )
    })
}

/// A heading's words in lower case, except codes written in capitals: `marketValueEUR`,
/// `market_value_eur` and `Market value (EUR)` all end in one naming the euro.
pub fn words(heading: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut word = String::new();
    let mut last_lower = false;
    for c in heading.chars() {
        let starts = !c.is_alphanumeric() || (c.is_uppercase() && last_lower);
        if starts && !word.is_empty() {
            out.push(std::mem::take(&mut word));
        }
        if c.is_alphanumeric() {
            word.push(c);
        }
        last_lower = c.is_lowercase();
    }
    if !word.is_empty() {
        out.push(word);
    }
    for w in &mut out {
        if !(w.len() >= 3 && w.chars().all(char::is_uppercase)) {
            *w = w.to_lowercase();
        }
    }
    // A heading all in capitals says nothing by them.
    if !heading.chars().any(char::is_lowercase) {
        for w in &mut out {
            if !matches!(w.as_str(), "EUR" | "USD" | "GBP" | "CHF" | "AED") {
                *w = w.to_lowercase();
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headings_name_currencies_only_for_amounts() {
        for (heading, want) in [
            ("market_value_eur", Some("EUR")),
            ("marketValueEUR", Some("EUR")),
            ("Price (€)", Some("EUR")),
            ("eur", Some("EUR")),
            ("Total USD", Some("USD")),
            ("AMOUNT_EUR", Some("EUR")),
            ("currency_units_per_eur", None),
            ("eur_usd", None),
            ("fx_rate_eur", None),
            ("eur_share_pct", None),
            ("all", None),
            ("try_count", None),
            ("quantity", None),
            ("amount", None),
        ] {
            assert_eq!(
                in_heading(heading).as_ref().map(Cur::code),
                want,
                "{heading}"
            );
        }
    }

    #[test]
    fn amounts_are_told_from_other_numbers() {
        for h in ["amount", "running_balance", "total_fees", "Net", "price"] {
            assert!(is_amount(h), "{h}");
        }
        for h in [
            "exchange_rate",
            "price_source",
            "quantity",
            "value_date",
            "currency",
        ] {
            assert!(!is_amount(h), "{h}");
        }
    }
}
