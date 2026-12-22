//! The table a command works on: a file, or one of the app's own by its title.

use std::path::{Path, PathBuf};

use rune::prefs::Prefs;
use serde_json::json;

use super::args::Args;
use crate::app::{APP_ID, now_serial};
use crate::engine::filter::Filter;
use crate::engine::refs::col_index;
use crate::engine::{Calc, Cur, On, Pos, Rect, Sheet, col_name, date};
use crate::files::project::Settings;
use crate::files::{Table, library};
use crate::store::{self, Doc, Saved};

pub enum From {
    File(Box<Table>),
    /// One of the app's tables: its id, title, and when it last changed.
    App(String, String, i64),
}

pub struct Source {
    pub from: From,
    pub sheet: Sheet,
    pub calc: Calc,
    pub settings: Settings,
}

/// The app's own tables as last saved.
pub fn app_tables() -> Vec<Doc> {
    let mut docs = store::load(&Prefs::open(APP_ID)).unwrap_or_default();
    docs.sort_by_key(|d| std::cmp::Reverse(d.modified));
    docs
}

/// Lets formulas read the app's tables by title.
fn share_titles() {
    let titled = app_tables()
        .into_iter()
        .rev()
        .map(|d| (d.title.trim().to_lowercase(), d.sheet))
        .collect();
    library::shared().set_titled(titled);
}

/// A folder of settings for a file that may be given without one.
fn folder(file: &Path) -> PathBuf {
    match file.parent() {
        Some(d) if !d.as_os_str().is_empty() => d.into(),
        _ => PathBuf::from("."),
    }
}

/// Settings for a file, or for the app's own tables, put to use.
pub fn settings(file: Option<&Path>) -> Result<Settings, String> {
    let dir = file.map(folder);
    let s = Settings::load(dir.as_deref())?;
    crate::engine::locale::set(s.locale);
    Ok(s)
}

impl Source {
    /// `prices.csv`, or `@Monthly Budget`.
    pub fn open(name: &str) -> Result<Self, String> {
        let Some(title) = name.strip_prefix('@') else {
            let settings = settings(Some(Path::new(name)))?;
            let (table, sheet) = Table::open(Path::new(name))?;
            return Ok(Self::file(table, sheet, settings));
        };
        let settings = settings(None)?;
        let docs = app_tables();
        let found: Vec<&Doc> = docs
            .iter()
            .filter(|d| d.id == title || d.title.trim().eq_ignore_ascii_case(title.trim()))
            .collect();
        let doc = match found[..] {
            [doc] => doc,
            [] => {
                return Err(format!(
                    "There is no table called {title:?} in the app. `tables list` shows them."
                ));
            }
            _ => {
                let ids: Vec<String> = found.iter().map(|d| format!("@{}", d.id)).collect();
                return Err(format!(
                    "Several tables are called {title:?}. Use one of their ids: {}.",
                    ids.join(", ")
                ));
            }
        };
        let from = From::App(doc.id.clone(), doc.title.clone(), doc.modified);
        Ok(Self::with(from, doc.sheet.clone(), settings, None))
    }

    /// A sheet that isn't kept anywhere.
    pub fn app(sheet: Sheet, settings: Settings) -> Self {
        let from = From::App(String::new(), String::new(), 0);
        Self::with(from, sheet, settings, None)
    }

    pub fn file(table: Table, sheet: Sheet, settings: Settings) -> Self {
        let path = Some(table.path.clone());
        Self::with(From::File(Box::new(table)), sheet, settings, path)
    }

    fn with(from: From, sheet: Sheet, settings: Settings, path: Option<PathBuf>) -> Self {
        let mut calc = Calc::default();
        calc.world = settings.world(path);
        // Only formulas that read other tables need the app's.
        if sheet
            .cells()
            .values()
            .any(|c| c.is_formula() && c.input.contains('!'))
        {
            share_titles();
        }
        let mut out = Self {
            from,
            sheet,
            calc,
            settings,
        };
        out.run();
        out
    }

    pub fn run(&mut self) {
        self.calc.run(&self.sheet, now_serial());
    }

    /// Runs formulas given on the command line, which may name the app's tables.
    pub fn share(&self, formulas: &[String]) {
        if formulas.iter().any(|f| f.contains('!')) {
            share_titles();
        }
    }

    pub fn title(&self) -> String {
        match &self.from {
            From::File(t) => t.title(),
            From::App(_, title, _) => title.clone(),
        }
    }

    /// Puts an edited sheet back where it came from. Returns whether anything changed.
    pub fn save(&mut self) -> Result<bool, String> {
        match &mut self.from {
            From::File(t) => {
                if t.is_changed() {
                    return Err(format!(
                        "{} changed while this ran. Nothing was written; try again.",
                        t.path.display()
                    ));
                }
                t.save(&self.sheet, &self.calc)
            }
            From::App(id, title, modified) => {
                let doc = Doc::new(id.clone(), title.clone(), *modified, self.sheet.clone());
                let args = json!({"id": id, "had": modified, "table": Saved::of(&doc).json()});
                #[cfg(unix)]
                crate::mcp::forward("replace_table", &args)?;
                #[cfg(not(unix))]
                drop(args);
                Ok(true)
            }
        }
    }

    /// The table's own rows: without headings, or totals under it.
    pub fn data_rows(&self) -> std::ops::Range<u32> {
        let first = u32::from(self.sheet.header);
        first..self.sheet.data().1.max(first)
    }

    /// Every column in use, headed or not.
    pub fn columns(&self) -> Vec<u32> {
        let cols = self.calc.extent(&self.sheet).0;
        let rows = self.sheet.data().1;
        (0..cols)
            .filter(|c| {
                // A column of only totals or notes under the table isn't one of its own.
                let block = Rect::new(Pos::new(*c, 0), Pos::new(*c, rows.max(1) - 1));
                *c < self.sheet.data().0
                    || self.calc.summary(block).filled > 0
                    || self
                        .sheet
                        .filled(block)
                        .iter()
                        .any(|p| !self.sheet.input(*p).is_empty())
            })
            .collect()
    }

    /// A column's heading, or its letter without one.
    pub fn name(&self, col: u32) -> String {
        let heading = self.heading(col);
        if heading.is_empty() {
            col_name(col)
        } else {
            heading
        }
    }

    pub fn heading(&self, col: u32) -> String {
        if self.sheet.header {
            self.calc
                .display(&self.sheet, Pos::new(col, 0))
                .trim()
                .to_string()
        } else {
            String::new()
        }
    }

    /// A column by heading, or by letter when nothing is headed that.
    pub fn column(&self, name: &str) -> Result<u32, String> {
        let names = crate::engine::eval::Names::of(&self.sheet);
        let used = self.calc.extent(&self.sheet).0;
        names
            .find(name)
            .or_else(|| {
                let letters = name.len() <= 3 && name.chars().all(|c| c.is_ascii_uppercase());
                col_index(name).filter(|c| letters && *c < used)
            })
            .ok_or_else(|| {
                let all: Vec<String> = self.columns().iter().map(|c| self.name(*c)).collect();
                format!(
                    "There is no column {name:?}. The columns are: {}.",
                    all.join(", ")
                )
            })
    }

    /// The rows that pass every `--where`.
    pub fn filtered(&self, args: &Args) -> Result<Vec<u32>, String> {
        let tests = args
            .all("where")
            .iter()
            .map(|w| {
                let (name, test) = Filter::split(w).ok_or_else(|| {
                    format!("--where {w:?} isn’t a test. Write one like \"currency=USD\", \"amount>=100\" or \"name~coffee\".")
                })?;
                Ok((self.column(name)?, test))
            })
            .collect::<Result<Vec<_>, String>>()?;
        Ok(self
            .data_rows()
            .filter(|row| {
                tests.iter().all(|(col, test)| {
                    let p = Pos::new(*col, *row);
                    let input = self.sheet.input(p);
                    let shown = if input.starts_with('=') {
                        self.calc.plain(p)
                    } else {
                        input.to_string()
                    };
                    test.passes(&self.calc.value(p), &shown)
                })
            })
            .collect())
    }

    /// The currency `--in` asks for.
    pub fn target(&self, args: &Args) -> Result<Option<Cur>, String> {
        args.get("in").map(currency).transpose()
    }

    /// Which day's rates to use: `--date` as a column or a day, or the table's own dates.
    pub fn on(&self, args: &Args) -> Result<On, String> {
        if let Some(d) = args.get("date") {
            if d.eq_ignore_ascii_case("today") {
                return Ok(On::Day(now_serial().floor()));
            }
            if let Some(day) = date::parse(d) {
                return Ok(On::Day(day));
            }
            return self.column(d).map(On::Column);
        }
        if let Some(c) = self.sheet.date_column() {
            return Ok(On::Column(c));
        }
        let all: Vec<String> = self
            .sheet
            .date_columns()
            .iter()
            .map(|c| self.name(*c))
            .collect();
        Err(if all.is_empty() {
            "The table has no dates, so say which day’s rates to use: --date 2026-12-21 or --date today.".into()
        } else {
            format!(
                "Say which date sets the exchange rate: --date with one of {}, or a day.",
                all.join(", ")
            )
        })
    }
}

pub fn currency(code: &str) -> Result<Cur, String> {
    Cur::named(code)
        .or_else(|| Cur::new(&code.to_uppercase()))
        .ok_or_else(|| format!("{code:?} isn’t a currency. Use a code like EUR."))
}
