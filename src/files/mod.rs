//! Tables kept in CSV files, which stay plain files for every other program.

pub mod csv;
pub mod folders;
pub mod library;
pub mod project;
pub mod view;

use std::collections::BTreeMap;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use csv::Csv;
use project::{Stamp, stamp};
use view::View;

use crate::engine::look::Show;
use crate::engine::refs::{MAX_COLS, MAX_ROWS};
use crate::engine::schema::{self, Column, Money};
use crate::engine::value::parse_literal;
use crate::engine::{Calc, Cell, Format, Pos, Sheet, Style, Value, locale};

/// A CSV file and its view as last read or written.
#[derive(Clone, Debug)]
pub struct Table {
    pub path: PathBuf,
    csv: Csv,
    view: View,
    stamps: [Stamp; 2],
}

/// Whether a file is one to open as a table.
pub fn is_table(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| ["csv", "tsv", "tab", "psv"].contains(&e.to_lowercase().as_str()))
}

fn separator(path: &Path) -> Option<char> {
    match path.extension()?.to_str()?.to_lowercase().as_str() {
        "tsv" | "tab" => Some('\t'),
        "psv" => Some('|'),
        _ => None,
    }
}

/// Whether the first row names the columns, rather than being data itself.
fn has_header(csv: &Csv) -> bool {
    if csv.rows() == 0 {
        return true;
    }
    let first = csv.row(0);
    let next = if csv.rows() > 1 {
        csv.row(1)
    } else {
        Vec::new()
    };
    // Years name columns too, unless more of them follow.
    let year = |s: &str| {
        let s = s.trim();
        s.len() == 4 && s.parse::<u32>().is_ok_and(|n| (1900..2100).contains(&n))
    };
    let (mut filled, mut numbers) = (0, 0);
    for (i, c) in first
        .iter()
        .enumerate()
        .filter(|(_, c)| !c.trim().is_empty())
    {
        let heading = year(c) && !next.get(i).is_some_and(|n| year(n));
        filled += 1;
        numbers += usize::from(!heading && !matches!(parse_literal(c).0, Value::Text(_)));
    }
    filled > 0 && numbers * 2 < filled
}

fn infer(sheet: &Sheet, cols: u32, rows: u32, semicolons: bool) -> BTreeMap<u32, Column> {
    let first = u32::from(sheet.header);
    let headings: Vec<String> = (0..cols)
        .map(|c| match sheet.header {
            true => sheet.input(Pos::new(c, 0)).to_string(),
            false => String::new(),
        })
        .collect();
    schema::infer(
        &headings,
        rows.saturating_sub(first),
        |r, c| sheet.input(Pos::new(c, r + first)),
        semicolons,
        locale::current().month_first,
    )
}

/// Has columns show as what they hold again, after someone chose otherwise.
pub fn automatic(sheet: &mut Sheet, cols: std::ops::RangeInclusive<u32>) {
    let (n, rows) = sheet.data();
    let mut inferred = infer(sheet, n, rows, false);
    let columns = Rc::make_mut(&mut sheet.columns);
    for c in cols {
        if let Some(new) = inferred.remove(&c) {
            let hidden = columns.get(&c).is_some_and(|c| c.hidden);
            columns.insert(c, Column { hidden, ..new });
        }
    }
}

/// The sheet a file's text makes, before its view.
fn sheet_of(csv: &Csv, header: bool) -> Result<Sheet, String> {
    let (cols, rows) = (csv.cols(), csv.rows());
    if cols > MAX_COLS as usize || rows > MAX_ROWS as usize - 100 {
        return Err(format!(
            "It has {rows} rows and {cols} columns, more than the {MAX_ROWS} and {MAX_COLS} Tables can show."
        ));
    }
    let mut cells = BTreeMap::new();
    for r in 0..rows {
        for (c, input) in csv.row(r).into_iter().enumerate() {
            if input.is_empty() {
                continue;
            }
            // What another program wrote is data, whatever it looks like.
            let style = Style {
                format: if input.starts_with('=') {
                    Format::Text
                } else {
                    Format::Auto
                },
                ..Style::default()
            };
            let cell = Cell {
                input: input.into(),
                style,
            };
            cells.insert(Pos::new(c as u32, r as u32), cell);
        }
    }
    let mut sheet = Sheet::with(cells);
    sheet.header = header;
    sheet.file = Some((cols as u32, rows as u32));
    sheet.columns = Rc::new(infer(&sheet, cols as u32, rows as u32, csv.sep == ';'));
    Ok(sheet)
}

/// Writes a file whole or not at all: a crash halfway leaves the old one.
pub fn replace(path: &Path, bytes: &[u8]) -> io::Result<()> {
    // Through a link, to the file itself.
    let path = path.canonicalize().unwrap_or_else(|_| path.into());
    let dir = path.parent().filter(|d| !d.as_os_str().is_empty());
    if let Some(d) = dir {
        std::fs::create_dir_all(d)?;
    }
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let temp = path.with_file_name(format!(".{name}.{}.tmp", std::process::id()));
    let done = (|| {
        let mut f = std::fs::File::create(&temp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        if let Ok(meta) = std::fs::metadata(&path) {
            std::fs::set_permissions(&temp, meta.permissions())?;
        }
        std::fs::rename(&temp, &path)
    })();
    if done.is_err() {
        std::fs::remove_file(&temp).ok();
    }
    done
}

impl Table {
    pub fn open(path: &Path) -> Result<(Self, Sheet), String> {
        let wrong = |e: String| format!("Can’t open {}: {e}", path.display());
        let path = path.canonicalize().map_err(|e| wrong(plain_error(&e)))?;
        if path.is_dir() {
            return Err(wrong("It’s a folder.".into()));
        }
        let stamps = stamps(&path);
        let bytes = std::fs::read(&path).map_err(|e| wrong(plain_error(&e)))?;
        Self::from_bytes(path.clone(), &bytes, stamps).map_err(wrong)
    }

    /// Reads a file's text with the view that is beside it now, for comparing versions of it.
    pub fn from_bytes(
        path: PathBuf,
        bytes: &[u8],
        stamps: [Stamp; 2],
    ) -> Result<(Self, Sheet), String> {
        let csv = Csv::read(bytes, separator(&path))?;
        let side = view::path_of(&path);
        let view = match std::fs::read_to_string(&side) {
            Ok(text) => View::parse(&text).map_err(|e| format!("{}: {e}", side.display()))?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => View::default(),
            Err(e) => return Err(format!("{}: {e}", side.display())),
        };
        let mut sheet = sheet_of(&csv, view.header.unwrap_or_else(|| has_header(&csv)))?;
        view.apply(&mut sheet);
        let table = Self {
            path,
            csv,
            view,
            stamps,
        };
        Ok((table, sheet))
    }

    /// A new file, written when it's first saved.
    pub fn create(path: &Path) -> Result<(Self, Sheet), String> {
        if path.exists() {
            return Err(format!("{} is already there.", path.display()));
        }
        let path = std::path::absolute(path).map_err(|e| e.to_string())?;
        let csv = Csv::new(separator(&path).unwrap_or(','));
        let mut sheet = Sheet::default();
        sheet.header = true;
        sheet.file = Some((0, 0));
        let table = Self {
            path,
            csv,
            view: View::default(),
            stamps: [None, None],
        };
        Ok((table, sheet))
    }

    pub fn title(&self) -> String {
        self.path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    }

    /// Whether another program has written the file or its view since.
    pub fn is_changed(&self) -> bool {
        stamps(&self.path) != self.stamps
    }

    /// Takes what is there now as seen, without reading it.
    pub fn saw(&mut self) {
        self.stamps = stamps(&self.path);
    }

    /// Brings a sheet in line with the file just written: rows and columns typed at its edge are
    /// part of it now, and new columns show as what they hold.
    pub fn settle(&self, sheet: &mut Sheet) {
        let (cols, rows) = sheet.data();
        let old = sheet.file.replace((cols, rows)).map_or(0, |f| f.0);
        let inferred = infer(sheet, cols, rows, self.csv.sep == ';');
        let columns = Rc::make_mut(&mut sheet.columns);
        for (c, new) in inferred {
            let column = columns.entry(c).or_default();
            if (c >= old || (column.format == Format::Auto && column.money == Money::None))
                && !column.chosen
            {
                *column = Column {
                    hidden: column.hidden,
                    decimals: column.decimals,
                    ..new
                };
            }
        }
    }

    /// The file's text and its view as a sheet would have them.
    pub fn contents(&self, sheet: &Sheet, calc: &Calc) -> (Vec<u8>, View) {
        let (cols, rows) = sheet.data();
        let mut table: Vec<Vec<String>> = (0..rows)
            .map(|r| {
                (0..cols)
                    .map(|c| {
                        let p = Pos::new(c, r);
                        match sheet.cell(p) {
                            Some(cell) if cell.is_formula() => calc.plain(p),
                            Some(cell) => cell.input.to_string(),
                            None => String::new(),
                        }
                    })
                    .collect()
            })
            .collect();
        // Rows added and then emptied again.
        while table.len() > self.csv.rows()
            && table.last().is_some_and(|r| r.iter().all(String::is_empty))
        {
            table.pop();
        }
        let bytes = self.csv.write(&table);
        let inferred = infer(sheet, cols, rows, self.csv.sep == ';');
        let header = Csv::read(&bytes, Some(self.csv.sep)).is_ok_and(|c| has_header(&c));
        (bytes, View::of(sheet, calc, &inferred, header))
    }

    /// Writes what changed. The view is only written, or made, when it says something new, so
    /// the notes a person keeps in it stay.
    pub fn save(&mut self, sheet: &Sheet, calc: &Calc) -> Result<bool, String> {
        let (bytes, view) = self.contents(sheet, calc);
        let wrong =
            |p: &Path, e: io::Error| format!("Can’t save {}: {}", p.display(), plain_error(&e));
        let old = std::fs::read(&self.path).ok();
        let changed = old.as_deref() != Some(&bytes[..]);
        if changed {
            replace(&self.path, &bytes).map_err(|e| wrong(&self.path, e))?;
        }
        let new_view = view != self.view;
        if new_view {
            let side = view::path_of(&self.path);
            let written = if view.is_empty() {
                match std::fs::remove_file(&side) {
                    Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
                    _ => Ok(()),
                }
            } else {
                let title = self.title();
                let text = format!(
                    "# How Tables shows {title}, with its formulas. The data itself is in that file.\n\n{}",
                    view.toml()
                );
                replace(&side, text.as_bytes())
            };
            written.map_err(|e| wrong(&side, e))?;
        }
        self.csv = Csv::read(&bytes, Some(self.csv.sep))?;
        self.view = view;
        self.stamps = stamps(&self.path);
        Ok(changed || new_view)
    }

    /// Keeps a version that lost to another program's, beside the file.
    pub fn save_aside(&self, sheet: &Sheet, calc: &Calc, when: &str) -> Result<PathBuf, String> {
        let stem = self.path.file_stem().unwrap_or_default().to_string_lossy();
        let ext = self.path.extension().unwrap_or_default().to_string_lossy();
        let mut to = self
            .path
            .with_file_name(format!("{stem} (yours, {when}).{ext}"));
        let mut n = 2;
        while to.exists() {
            to = self
                .path
                .with_file_name(format!("{stem} (yours, {when} {n}).{ext}"));
            n += 1;
        }
        let (bytes, view) = self.contents(sheet, calc);
        let wrong = |e: io::Error| format!("Can’t save {}: {}", to.display(), plain_error(&e));
        replace(&to, &bytes).map_err(wrong)?;
        if !view.is_empty() {
            replace(&view::path_of(&to), view.toml().as_bytes()).map_err(wrong)?;
        }
        Ok(to)
    }
}

fn stamps(path: &Path) -> [Stamp; 2] {
    [stamp(path), stamp(&view::path_of(path))]
}

fn plain_error(e: &io::Error) -> String {
    match e.kind() {
        io::ErrorKind::NotFound => "It isn’t there.".into(),
        io::ErrorKind::PermissionDenied => "You don’t have permission.".into(),
        _ => e.to_string(),
    }
}

/// Widths that show what the columns hold, given how wide text draws, bold or not. Long text is
/// cut off rather than pushing everything else out of view.
pub fn fit(
    sheet: &Sheet,
    calc: &Calc,
    wide: impl Fn(&str, bool, f32) -> f32,
) -> BTreeMap<u32, f32> {
    const PADDING: f32 = 20.0;
    const MOST: f32 = 280.0;
    const LOOK: u32 = 2_000;
    let (cols, rows) = calc.extent(sheet);
    let look: Vec<u32> = (0..rows.min(LOOK))
        .chain(rows.saturating_sub(200).max(LOOK)..rows)
        .collect();
    (0..cols)
        .map(|c| {
            let (mut text, mut number) = (0.0, 0.0);
            for r in &look {
                let p = Pos::new(c, *r);
                let mut shown = calc.display(sheet, p);
                let heading = *r == 0 && sheet.header;
                let dress = sheet.look.columns.get(&c).filter(|_| heading);
                if let Some(title) = dress.and_then(|k| k.title.as_ref()) {
                    shown.clone_from(title);
                }
                let style = sheet.style(p);
                let size = style.size.map_or(13.0, f32::from);
                let len = wide(
                    shown.lines().next().unwrap_or(""),
                    style.bold || heading,
                    size,
                );
                match calc.value(p) {
                    Value::Num(_) | Value::Money(..) => number = f32::max(number, len),
                    _ => text = f32::max(text, len),
                }
            }
            // Bars need room to differ in.
            let bars = sheet.look.columns.get(&c).and_then(|k| k.show) == Some(Show::Bars);
            let number = if bars { number + 56.0 } else { number };
            (
                c,
                (text.min(MOST).max(number) + PADDING)
                    .clamp(56.0, 420.0)
                    .round(),
            )
        })
        .collect()
}

#[cfg(test)]
mod tests;
