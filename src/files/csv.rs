//! CSV files, kept as they are.
//!
//! A file remembers how it was written: its separator, line endings, quotes and encoding. Saving
//! writes back every row and cell that didn't change byte for byte, so a small edit is a small
//! difference in version control.

use std::collections::{HashMap, VecDeque};
use std::ops::Range;

/// The separators looked for, most common first.
const SEPARATORS: [char; 4] = [',', ';', '\t', '|'];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Encoding {
    Utf8,
    /// Windows-1252, which older versions of Excel write.
    Western,
}

#[derive(Clone, Debug)]
pub struct Csv {
    text: String,
    bom: bool,
    encoding: Encoding,
    pub sep: char,
    records: Vec<Record>,
}

/// Where a row is in the text.
#[derive(Clone, Debug)]
struct Record {
    fields: Vec<Range<usize>>,
    /// Its line ending, empty on a last line without one.
    end: Range<usize>,
}

/// What the bytes 0x80 to 0x9F are in Windows-1252.
const WESTERN: [char; 32] = [
    '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}',
    '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
];

impl Csv {
    /// An empty file, written the way most programs expect.
    pub fn new(sep: char) -> Self {
        Self {
            text: String::new(),
            bom: false,
            encoding: Encoding::Utf8,
            sep,
            records: Vec::new(),
        }
    }

    /// `sep` is known for some file types. Otherwise it's worked out.
    pub fn read(bytes: &[u8], sep: Option<char>) -> Result<Self, String> {
        if bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF]) {
            return Err("It’s in UTF-16. Save it as UTF-8 first.".into());
        }
        if bytes.contains(&0) {
            return Err("It isn’t a text file.".into());
        }
        let (bom, body) = match bytes.strip_prefix(b"\xEF\xBB\xBF") {
            Some(rest) => (true, rest),
            None => (false, bytes),
        };
        let (text, encoding) = match std::str::from_utf8(body) {
            Ok(s) => (s.to_string(), Encoding::Utf8),
            Err(_) => {
                let read = |b: &u8| match b {
                    0x80..=0x9F => WESTERN[usize::from(b - 0x80)],
                    b => char::from(*b),
                };
                (body.iter().map(read).collect(), Encoding::Western)
            }
        };
        let sep = sep.unwrap_or_else(|| separator(&text));
        let records = split(&text, sep, usize::MAX);
        Ok(Self {
            text,
            bom,
            encoding,
            sep,
            records,
        })
    }

    pub fn rows(&self) -> usize {
        self.records.len()
    }

    /// The most cells any row has.
    pub fn cols(&self) -> usize {
        self.records
            .iter()
            .map(|r| r.fields.len())
            .max()
            .unwrap_or(0)
    }

    pub fn row(&self, i: usize) -> Vec<String> {
        self.records[i]
            .fields
            .iter()
            .map(|f| self.cell(f))
            .collect()
    }

    fn cell(&self, at: &Range<usize>) -> String {
        plain(&self.text[at.clone()])
    }

    /// The file with these rows in it, as bytes.
    pub fn write(&self, rows: &[Vec<String>]) -> Vec<u8> {
        let text = self.text_of(rows);
        if self.encoding == Encoding::Western
            && let Some(bytes) = western(&text)
        {
            return bytes;
        }
        let mut out = Vec::with_capacity(text.len() + 3);
        // Text Windows-1252 has no letters for turns the file into UTF-8, marked so Excel can tell.
        if self.bom || self.encoding == Encoding::Western {
            out.extend_from_slice(b"\xEF\xBB\xBF");
        }
        out.extend_from_slice(text.as_bytes());
        out
    }

    fn text_of(&self, rows: &[Vec<String>]) -> String {
        let old: Vec<Vec<String>> = (0..self.rows()).map(|i| self.row(i)).collect();
        let from = matched(&old, rows);
        let quoted = self.quoted_columns();
        let eol = self.eol();
        let ends = self.records.last().is_none_or(|r| !r.end.is_empty());
        let mut out = String::with_capacity(self.text.len() + 64);
        for (i, row) in rows.iter().enumerate() {
            match from[i] {
                Some(j) => self.write_row(&mut out, row, &old[j], &self.records[j]),
                None => {
                    for (c, cell) in row.iter().enumerate() {
                        if c > 0 {
                            out.push(self.sep);
                        }
                        let quote = quoted.get(c).copied().unwrap_or(false) && !cell.is_empty();
                        self.write_cell(&mut out, cell, quote);
                    }
                }
            }
            let own = from[i].map_or("", |j| &self.text[self.records[j].end.clone()]);
            if i + 1 < rows.len() || ends {
                out.push_str(if own.is_empty() { eol } else { own });
            }
        }
        out
    }

    /// Writes a row over the one it was, reusing the text of every cell that is the same.
    fn write_row(&self, out: &mut String, row: &[String], old: &[String], record: &Record) {
        // Cells the file never had stay out unless they hold something.
        let filled = row.iter().rposition(|c| !c.is_empty()).map_or(0, |i| i + 1);
        let row = &row[..row.len().min(filled.max(old.len()))];
        let same = |a: &[String], b: &[String]| a.iter().zip(b).take_while(|(a, b)| a == b).count();
        let front = same(row, old);
        let back = if row.len() == old.len() {
            0
        } else {
            row[front..]
                .iter()
                .rev()
                .zip(old[front..].iter().rev())
                .take_while(|(a, b)| a == b)
                .count()
        };
        for (c, cell) in row.iter().enumerate() {
            if c > 0 {
                out.push(self.sep);
            }
            let at = if c >= row.len() - back {
                Some(old.len() - (row.len() - c))
            } else if row.len() == old.len() || c < front {
                Some(c)
            } else {
                None
            };
            let raw = at.map(|i| &self.text[record.fields[i].clone()]);
            match (at, raw) {
                (Some(i), Some(raw)) if old[i] == *cell => out.push_str(raw),
                (_, raw) => {
                    let quote = raw.is_some_and(|r| r.starts_with('"')) && !cell.is_empty();
                    self.write_cell(out, cell, quote);
                }
            }
        }
    }

    fn write_cell(&self, out: &mut String, cell: &str, quote: bool) {
        if quote || cell.contains([self.sep, '"', '\n', '\r']) {
            out.push('"');
            out.push_str(&cell.replace('"', "\"\""));
            out.push('"');
        } else {
            out.push_str(cell);
        }
    }

    /// The columns whose every cell under the heading is in quotes.
    fn quoted_columns(&self) -> Vec<bool> {
        let rows = if self.records.len() > 1 {
            &self.records[1..]
        } else {
            &self.records[..]
        };
        (0..self.cols())
            .map(|c| {
                let mut raws = rows
                    .iter()
                    .filter_map(|r| r.fields.get(c))
                    .map(|f| &self.text[f.clone()])
                    .filter(|s| !s.is_empty())
                    .peekable();
                raws.peek().is_some() && raws.all(|s| s.starts_with('"'))
            })
            .collect()
    }

    /// The line ending most rows have.
    fn eol(&self) -> &str {
        let crlf = self.records.iter().filter(|r| r.end.len() == 2).count();
        if crlf * 2 > self.records.len() {
            "\r\n"
        } else {
            "\n"
        }
    }
}

/// Which old row each new one was: the same text, preferably in the same place, and otherwise
/// the rows left over, in order.
fn matched(old: &[Vec<String>], new: &[Vec<String>]) -> Vec<Option<usize>> {
    fn key(row: &[String]) -> &[String] {
        let end = row.iter().rposition(|c| !c.is_empty()).map_or(0, |i| i + 1);
        &row[..end]
    }
    let mut from = vec![None; new.len()];
    let mut taken = vec![false; old.len()];
    for i in 0..new.len().min(old.len()) {
        if key(&new[i]) == key(&old[i]) {
            (from[i], taken[i]) = (Some(i), true);
        }
    }
    let mut left: HashMap<&[String], VecDeque<usize>> = HashMap::new();
    for (j, row) in old.iter().enumerate().filter(|(j, _)| !taken[*j]) {
        left.entry(key(row)).or_default().push_back(j);
    }
    for (i, row) in new.iter().enumerate() {
        if from[i].is_none()
            && let Some(j) = left.get_mut(key(row)).and_then(VecDeque::pop_front)
        {
            (from[i], taken[j]) = (Some(j), true);
        }
    }
    let changed = from.iter().filter(|f| f.is_none()).count();
    if changed == taken.iter().filter(|t| !**t).count() {
        let mut rest = (0..old.len()).filter(|j| !taken[*j]);
        for f in from.iter_mut().filter(|f| f.is_none()) {
            *f = rest.next();
        }
    }
    from
}

fn western(text: &str) -> Option<Vec<u8>> {
    text.chars()
        .map(|c| match u32::from(c) {
            n @ (0..=0x7F | 0xA0..=0xFF) => Some(n as u8),
            _ => WESTERN.iter().position(|w| *w == c).map(|i| i as u8 + 0x80),
        })
        .collect()
}

/// A field's text without its quotes.
fn plain(raw: &str) -> String {
    let Some(inner) = raw.strip_prefix('"') else {
        return raw.into();
    };
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '"' {
            out.push(c);
        } else if chars.peek() == Some(&'"') {
            chars.next();
            out.push('"');
        } else {
            out.extend(chars.by_ref());
        }
    }
    out
}

fn split(text: &str, sep: char, limit: usize) -> Vec<Record> {
    let bytes = text.as_bytes();
    let sep = sep as u8;
    let mut records = Vec::new();
    let mut i = 0;
    while i < bytes.len() && records.len() < limit {
        let mut fields = Vec::new();
        let end = loop {
            let start = i;
            if bytes.get(i) == Some(&b'"') {
                i += 1;
                while i < bytes.len() {
                    if bytes[i] != b'"' {
                        i += 1;
                    } else if bytes.get(i + 1) == Some(&b'"') {
                        i += 2;
                    } else {
                        i += 1;
                        break;
                    }
                }
            }
            while i < bytes.len() && !matches!(bytes[i], b'\n' | b'\r') && bytes[i] != sep {
                i += 1;
            }
            fields.push(start..i);
            if i < bytes.len() && bytes[i] == sep {
                i += 1;
                continue;
            }
            let at = i;
            if bytes.get(i) == Some(&b'\r') && bytes.get(i + 1) == Some(&b'\n') {
                i += 2;
            } else if i < bytes.len() {
                i += 1;
            }
            break at..i;
        };
        records.push(Record { fields, end });
    }
    records
}

/// The separator that parts the first rows into the same number of cells, the more the better.
fn separator(text: &str) -> char {
    let score = |sep: char| {
        let rows = split(text, sep, 30);
        let width = rows.first().map_or(0, |r| r.fields.len());
        let even = rows.iter().filter(|r| r.fields.len() == width).count();
        if width < 2 {
            0
        } else {
            even * 1000 / rows.len() * 100 + width.min(99)
        }
    };
    let mut best = (',', 0);
    for sep in SEPARATORS {
        let s = score(sep);
        if s > best.1 {
            best = (sep, s);
        }
    }
    best.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edit(text: &str, f: impl FnOnce(&mut Vec<Vec<String>>)) -> String {
        let csv = Csv::read(text.as_bytes(), None).unwrap();
        let mut rows: Vec<_> = (0..csv.rows()).map(|i| csv.row(i)).collect();
        f(&mut rows);
        String::from_utf8(csv.write(&rows)).unwrap()
    }

    #[test]
    fn files_come_back_byte_for_byte() {
        for text in [
            "",
            "a",
            "a,b\n1,2\n",
            "a,b\r\n1,2",
            "a;b\r\n\"1\";2\n",
            "a,b\n\"x \"\"y\"\"\",\"multi\nline\"\n\n,,\n",
            "\u{feff}a\tb\n1\t2\n",
            "a,b,c\n1\n1,2,3,4\n",
            "a,b\n\"\",\"q\"z\n",
        ] {
            assert_eq!(edit(text, |_| {}), text, "{text:?}");
        }
        let western = b"naam;prijs\nCaf\xe9;\x80 5\n";
        let csv = Csv::read(western, None).unwrap();
        assert_eq!(csv.row(1), ["Café", "€ 5"]);
        let rows: Vec<_> = (0..2).map(|i| csv.row(i)).collect();
        assert_eq!(csv.write(&rows), western);
    }

    #[test]
    fn an_edit_touches_only_its_own_cell() {
        let text = "a,b,c\r\n\"1\",2,\"x, y\"\r\n\"3\",4,z\n";
        assert_eq!(
            edit(text, |r| r[1][1] = "20".into()),
            "a,b,c\r\n\"1\",20,\"x, y\"\r\n\"3\",4,z\n"
        );
        assert_eq!(
            edit(text, |r| r[2][0] = "5".into()),
            "a,b,c\r\n\"1\",2,\"x, y\"\r\n\"5\",4,z\n",
            "the cell stays quoted"
        );
    }

    #[test]
    fn rows_and_columns_move_with_their_own_text() {
        let text = "a,b\n\"1\",x\n2,\"y\"\n3,z";
        assert_eq!(edit(text, |r| r.swap(1, 2)), "a,b\n2,\"y\"\n\"1\",x\n3,z");
        assert_eq!(edit(text, |r| drop(r.remove(3))), "a,b\n\"1\",x\n2,\"y\"");
        assert_eq!(
            edit(text, |r| r.push(vec!["4".into(), "w".into()])),
            "a,b\n\"1\",x\n2,\"y\"\n3,z\n4,w"
        );
        assert_eq!(
            edit(text, |r| r.iter_mut().for_each(|r| r.insert(1, "n".into()))),
            "a,n,b\n\"1\",n,x\n2,n,\"y\"\n3,n,z"
        );
        assert_eq!(
            edit("a,b\n\"1\",x\n", |r| r.push(vec!["4".into(), "w".into()])),
            "a,b\n\"1\",x\n\"4\",w\n",
            "a new row quotes the columns the others do"
        );
    }

    #[test]
    fn short_rows_stay_short() {
        let pad = |r: &mut Vec<Vec<String>>| r.iter_mut().for_each(|r| r.resize(4, String::new()));
        assert_eq!(edit("a,b,c,d\n1\n1,2\n", pad), "a,b,c,d\n1\n1,2\n");
        assert_eq!(
            edit("a,b,c,d\n1\n1,2\n", |r| {
                pad(r);
                r[1][1] = "9".into();
            }),
            "a,b,c,d\n1,9\n1,2\n"
        );
    }

    #[test]
    fn separators_are_told_apart() {
        let sep = |s: &str| Csv::read(s.as_bytes(), None).unwrap().sep;
        assert_eq!(sep("a;b\n1,5;2,5\n"), ';');
        assert_eq!(sep("a,b\n\"x;y;z\",2\n"), ',');
        assert_eq!(sep("a\tb\n1,5\t2\n"), '\t');
        assert_eq!(sep("one column\nhello, there\n"), ',');
        assert!(Csv::read(b"\xff\xfea\0", None).is_err());
    }
}
