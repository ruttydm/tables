//! Dates as spreadsheet serial numbers: whole days since 30 December 1899, time as the fraction.

use super::locale::{Dates, Locale};
use super::value::Format;

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
const MONTHS_LONG: [&str; 12] = [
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
const DAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

/// Serial of the Unix epoch.
pub const UNIX_EPOCH: f64 = 25_569.0;

/// Days since 1970-01-01 for a proleptic Gregorian date (Howard Hinnant's `days_from_civil`).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The serial of a date. Months and days past their end roll over, as `DATE` allows.
pub fn serial(y: i64, m: i64, d: i64) -> f64 {
    let y = y + (m - 1).div_euclid(12);
    let m = (m - 1).rem_euclid(12) + 1;
    (days_from_civil(y, m, 1) + d - 1) as f64 + UNIX_EPOCH
}

/// `(year, month, day)` of a serial, or `None` outside years 1 to 9999.
pub fn civil(serial: f64) -> Option<(i64, i64, i64)> {
    if !(-693_593.0..2_958_466.0).contains(&serial) {
        return None;
    }
    let z = serial.floor() as i64 - UNIX_EPOCH as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    Some((yoe + era * 400 + i64::from(m <= 2), m, d))
}

pub fn days_in_month(y: i64, m: i64) -> i64 {
    (serial(y, m + 1, 1) - serial(y, m, 1)) as i64
}

/// 0 is Sunday.
pub fn weekday(serial: f64) -> i64 {
    (serial.floor() as i64 - 1).rem_euclid(7)
}

pub fn month_name(m: i64) -> &'static str {
    MONTHS[(m - 1) as usize]
}

fn valid(y: i64, m: i64, d: i64) -> Option<f64> {
    ((1..=9999).contains(&y) && (1..=12).contains(&m) && d >= 1 && d <= days_in_month(y, m))
        .then(|| serial(y, m, d))
}

/// Reads stored dates: `2026-12-21`, with a time after it or without, `12/21/2026`, `12/21/26`,
/// `Dec 21, 2026`, and `21 Dec 2026`.
pub fn parse(s: &str) -> Option<f64> {
    if s.len() > 10
        && s.is_char_boundary(10)
        && let Some(time) = s[10..].strip_prefix(['T', ' '])
    {
        return Some(parse(&s[..10]).filter(|_| s.as_bytes()[4] == b'-')? + parse_time(time)?);
    }
    parse_typed(s, true)
}

/// `09:30`, `09:30:15`, `09:30:15.250Z`, `09:30+02:00`. The zone is left out: a table shows the
/// time that was written.
fn parse_time(s: &str) -> Option<f64> {
    let s = s.strip_suffix('Z').unwrap_or(s);
    let s = match s.rfind(['+', '-']) {
        Some(i) if s[i + 1..].len() <= 5 => s[..i].trim_end(),
        _ => s,
    };
    let mut parts = s.split(':');
    let two = |p: Option<&str>, max: f64| {
        let p = p?;
        (p.len() == 2 && p.bytes().all(|b| b.is_ascii_digit()))
            .then(|| p.parse::<f64>().ok())?
            .filter(|n| *n < max)
    };
    let (h, m) = (two(parts.next(), 24.0)?, two(parts.next(), 60.0)?);
    let sec = match parts.next() {
        None => 0.0,
        Some(p) => {
            if !p.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
                return None;
            }
            p.parse::<f64>().ok().filter(|n| *n < 60.0)?
        }
    };
    parts
        .next()
        .is_none()
        .then_some((h * 3600.0 + m * 60.0 + sec) / 86_400.0)
}

/// [`parse`] for a date a person typed, where `3/4` may be 3 April. `.` and `-` also part days.
pub fn parse_typed(s: &str, month_first: bool) -> Option<f64> {
    let num = |p: &str| {
        (!p.is_empty() && p.len() <= 4 && p.bytes().all(|b| b.is_ascii_digit()))
            .then(|| p.parse::<i64>().ok())?
    };
    let split =
        |sep: char| -> Option<[&str; 3]> { s.split(sep).collect::<Vec<_>>().try_into().ok() };
    if let Some([y, m, d]) = split('-')
        && y.len() == 4
    {
        return valid(num(y)?, num(m)?, num(d)?);
    }
    if let Some([a, b, y]) = split('/').or_else(|| {
        if month_first { None } else { split('.').or_else(|| split('-')) }
    }) {
        let (m, d) = if month_first { (a, b) } else { (b, a) };
        let year = match y.len() {
            4 => num(y)?,
            2 => num(y).map(|y| if y < 50 { 2000 + y } else { 1900 + y })?,
            _ => return None,
        };
        return valid(year, num(m)?, num(d)?);
    }
    let words: [&str; 3] = s
        .split([' ', ','])
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .try_into()
        .ok()?;
    let month = |w: &str| {
        (0..12)
            .find(|&i| w.eq_ignore_ascii_case(MONTHS[i]) || w.eq_ignore_ascii_case(MONTHS_LONG[i]))
            .map(|i| i as i64 + 1)
    };
    if words[2].len() != 4 {
        return None;
    }
    let y = num(words[2])?;
    match (month(words[0]), month(words[1])) {
        (Some(m), None) => valid(y, m, num(words[1])?),
        (None, Some(m)) => valid(y, m, num(words[0])?),
        _ => None,
    }
}

/// The format a date found in text shows with.
pub fn format_of(serial: f64) -> Format {
    if serial.fract() == 0.0 {
        Format::Date
    } else {
        Format::DateTime
    }
}

/// `2026-12-21`, or `2026-12-21 09:30` with a time.
pub fn iso(serial: f64) -> String {
    let Some((y, m, d)) = civil(serial) else {
        return super::value::general(serial, 15);
    };
    let date = format!("{y:04}-{m:02}-{d:02}");
    let seconds = (serial.rem_euclid(1.0) * 86_400.0).round() as i64;
    if seconds == 0 || seconds == 86_400 {
        return date;
    }
    let (h, min, sec) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if sec == 0 {
        format!("{date} {h:02}:{min:02}")
    } else {
        format!("{date} {h:02}:{min:02}:{sec:02}")
    }
}

/// A date in the person's style, with the time when the serial has one.
pub fn display(serial: f64) -> Option<String> {
    display_in(serial, &super::locale::current())
}

pub fn display_in(serial: f64, l: &Locale) -> Option<String> {
    let (y, m, d) = civil(serial)?;
    let date = match l.dates {
        Dates::MonthFirst => format!("{} {d}, {y}", month_name(m)),
        Dates::DayFirst => format!("{d} {} {y}", month_name(m)),
        Dates::Iso => format!("{y:04}-{m:02}-{d:02}"),
        Dates::Slashes => format!("{d:02}/{m:02}/{y}"),
        Dates::SlashesMonthFirst => format!("{m:02}/{d:02}/{y}"),
        Dates::Dots => format!("{d:02}.{m:02}.{y}"),
    };
    let minutes = (serial.rem_euclid(1.0) * 1440.0 + 1e-6).floor() as i64;
    if minutes == 0 {
        return Some(date);
    }
    Some(format!("{date} {}", clock(minutes / 60, minutes % 60, l)))
}

/// `9:30 AM` or `09:30`.
pub fn clock(h: i64, min: i64, l: &Locale) -> String {
    if l.clock24 {
        return format!("{h:02}:{min:02}");
    }
    format!(
        "{}:{min:02} {}",
        (h + 11) % 12 + 1,
        if h < 12 { "AM" } else { "PM" }
    )
}

/// Formats with a `TEXT` date pattern: `yyyy`, `yy`, `mmmm`, `mmm`, `mm`, `m`, `dddd`, `ddd`,
/// `dd`, `d`.
pub fn pattern(serial: f64, pat: &str) -> Option<String> {
    let (y, m, d) = civil(serial)?;
    let mut out = String::new();
    let chars: Vec<char> = pat.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i].to_ascii_lowercase();
        let n = chars[i..]
            .iter()
            .take_while(|x| x.to_ascii_lowercase() == c)
            .count();
        match (c, n) {
            ('y', 1..=2) => out.push_str(&format!("{:02}", y.rem_euclid(100))),
            ('y', _) => out.push_str(&format!("{y:04}")),
            ('m', 1) => out.push_str(&m.to_string()),
            ('m', 2) => out.push_str(&format!("{m:02}")),
            ('m', 3) => out.push_str(month_name(m)),
            ('m', _) => out.push_str(MONTHS_LONG[(m - 1) as usize]),
            ('d', 1) => out.push_str(&d.to_string()),
            ('d', 2) => out.push_str(&format!("{d:02}")),
            ('d', 3) => out.push_str(&DAYS[weekday(serial) as usize][..3]),
            ('d', _) => out.push_str(DAYS[weekday(serial) as usize]),
            _ => out.extend(&chars[i..i + n]),
        }
        i += n;
    }
    Some(out)
}
