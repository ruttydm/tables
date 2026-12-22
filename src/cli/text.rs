//! Tables as text, for terminals and other programs.

use std::io::{self, IsTerminal, Write};

/// Prints without failing when the reader has seen enough, as `head` does.
pub fn out(s: &str) {
    #[cfg(test)]
    super::tests::printed(s);
    #[cfg(not(test))]
    io::stdout().lock().write_all(s.as_bytes()).ok();
}

pub fn note(s: &str) {
    if cfg!(test) {
        out(&format!("{s}\n"));
    } else {
        writeln!(io::stderr().lock(), "{s}").ok();
    }
}

fn styled(s: &str, code: &str) -> String {
    if io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none() && !cfg!(test) {
        format!("\x1b[{code}m{s}\x1b[0m")
    } else {
        s.into()
    }
}

pub fn dim(s: &str) -> String {
    styled(s, "2")
}

pub fn bold(s: &str) -> String {
    styled(s, "1")
}

pub fn red(s: &str) -> String {
    styled(s, "31")
}

pub fn green(s: &str) -> String {
    styled(s, "32")
}

pub fn yellow(s: &str) -> String {
    styled(s, "33")
}

/// How many columns of a terminal a letter takes: two for CJK and most emoji.
fn width(s: &str) -> usize {
    s.chars()
        .map(|c| match u32::from(c) {
            0x300..=0x36F | 0x200B..=0x200F | 0xFE00..=0xFE0F => 0,
            0x1100..=0x115F
            | 0x2E80..=0xA4CF
            | 0xAC00..=0xD7A3
            | 0xF900..=0xFAFF
            | 0xFE30..=0xFE6F
            | 0xFF00..=0xFF60
            | 0x1F300..=0x1FAFF => 2,
            _ => 1,
        })
        .sum()
}

/// One line, cut to a width.
fn cut(s: &str, most: usize) -> String {
    let line = s.replace(['\r', '\n', '\t'], " ");
    if width(&line) <= most {
        return line;
    }
    let mut out = String::new();
    for c in line.chars() {
        if width(&out) + 2 > most {
            break;
        }
        out.push(c);
    }
    out + "…"
}

pub struct Column {
    pub name: String,
    /// Numbers line up on the right.
    pub right: bool,
}

/// Columns side by side, with headings over a thin line.
pub fn grid(columns: &[Column], rows: &[Vec<String>], most: usize) -> String {
    let cells: Vec<Vec<String>> = rows
        .iter()
        .map(|r| r.iter().map(|c| cut(c, most)).collect())
        .collect();
    let names: Vec<String> = columns.iter().map(|c| cut(&c.name, most)).collect();
    let widths: Vec<usize> = names
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let widest = cells
                .iter()
                .filter_map(|r| r.get(i))
                .map(|c| width(c))
                .max();
            width(n).max(widest.unwrap_or(0))
        })
        .collect();
    let line = |cells: &[String]| {
        let parts: Vec<String> = cells
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let pad = " ".repeat(widths[i].saturating_sub(width(c)));
                if columns[i].right {
                    pad + c
                } else {
                    format!("{c}{pad}")
                }
            })
            .collect();
        parts.join("  ").trim_end().to_string()
    };
    let mut out = bold(&line(&names)) + "\n";
    let rule: Vec<String> = widths.iter().map(|w| "─".repeat(*w)).collect();
    out += &(dim(&rule.join("  ")) + "\n");
    for r in &cells {
        out += &(line(r) + "\n");
    }
    out
}

pub fn markdown(columns: &[Column], rows: &[Vec<String>]) -> String {
    let safe = |s: &String| s.replace('|', "\\|").replace(['\r', '\n'], " ");
    let line = |cells: Vec<String>| format!("| {} |\n", cells.join(" | "));
    let mut out = line(columns.iter().map(|c| safe(&c.name)).collect());
    out += &line(
        columns
            .iter()
            .map(|c| if c.right { "---:" } else { "---" }.to_string())
            .collect(),
    );
    for r in rows {
        out += &line(r.iter().map(safe).collect());
    }
    out
}

/// `1 row`, `2 rows`.
pub fn count(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}
