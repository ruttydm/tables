//! CSV files open in the window: read when first shown, saved as they are edited, and read again
//! when another program changes them.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use rune::{AppHandle, Tx};

use crate::app::{App, now_ms, now_serial};
use crate::engine::{Calc, Cell, Format, Pos, Rect, Sheet, Style, Value, locale};
use crate::files::project::{PROJECT, Settings, Stamp, stamp};
use crate::files::{Table, library, view};
use crate::grid;
use crate::store::{self, Doc, FileDoc};
use crate::theme::sized_width;

/// How often open files are looked at. Each look is a few `stat` calls.
const LOOK: Duration = Duration::from_millis(600);
/// The most files kept in the list.
const RECENT: usize = 30;

/// What the open table depends on, as it was when last read.
static WATCHED: Mutex<Vec<(PathBuf, Stamp)>> = Mutex::new(Vec::new());

/// Tells the app when a file it shows, or one its formulas read, has changed.
pub fn watch(app: AppHandle<App>) {
    std::thread::spawn(move || {
        let mut told: Vec<(PathBuf, Stamp)> = Vec::new();
        loop {
            std::thread::sleep(LOOK);
            let watched = WATCHED.lock().unwrap_or_else(|e| e.into_inner()).clone();
            let now: Vec<(PathBuf, Stamp)> =
                watched.iter().map(|(f, _)| (f.clone(), stamp(f))).collect();
            // Half a file may be there while another program writes it, so it must hold still for
            // one look before it's read.
            if now != watched && now == told {
                app.update(|app, tx| app.files_changed(tx));
            }
            told = now;
        }
    });
}

fn id_of(path: &Path) -> String {
    format!("file:{}", path.display())
}

/// Widths that show what the columns hold, measured as the grid draws it.
pub fn fit(sheet: &mut Sheet, calc: &Calc) {
    let widths = crate::files::fit(sheet, calc, sized_width);
    sheet.fitted = std::rc::Rc::new(widths);
}

/// A sheet from a file as one of the app's own, which say how each cell looks.
pub fn detached(sheet: &Sheet, calc: &Calc) -> Sheet {
    let mut out = Sheet::default();
    out.header = sheet.header;
    out.freeze = sheet.freeze;
    out.look = sheet.look.clone();
    for (p, cell) in sheet.cells() {
        let computed = calc.values().get(p);
        let style = match computed {
            Some(c) if !cell.is_formula() => Style {
                format: match c.format {
                    _ if p.row == 0 && sheet.header => Format::Auto,
                    Format::Auto if matches!(c.value, Value::Text(_)) => Format::Text,
                    f => f,
                },
                currency: c.value.currency(),
                ..cell.style
            },
            _ => cell.style,
        };
        let input = match computed {
            Some(c) if !cell.is_formula() && !matches!(c.value, Value::Text(_)) => calc.plain(*p),
            _ => cell.input.to_string(),
        };
        let input = input.into();
        out.put(*p, Cell { input, style });
    }
    for c in 0..sheet.used().0 {
        out.set_width(c, sheet.width(c).max(32.0));
    }
    out
}

impl App {
    /// The files in the list from last time. Ones that have gone are dropped.
    pub fn list_files(&mut self) {
        // The empty table a window starts with when there are none makes way for them.
        let blank = matches!(&self.docs[..], [d]
            if !d.is_file() && d.title.is_empty() && d.sheet == Sheet::default());
        for (path, modified) in store::load_files(&self.prefs) {
            if path.is_file() {
                self.docs.push(file_doc(path, modified));
            }
        }
        if blank && self.docs.len() > 1 {
            self.docs.remove(0);
        }
        self.load_folders();
        self.docs.sort_by_key(|d| std::cmp::Reverse(d.modified));
        self.show(0);
    }

    /// Lists a file that a folder names, and gives its id. Nothing is read until it's shown.
    pub fn list_file(&mut self, path: &Path) -> String {
        let id = id_of(path);
        if !self.docs.iter().any(|d| d.id == id) {
            let changed = std::fs::metadata(path).and_then(|m| m.modified()).ok();
            let changed = changed
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_millis() as i64);
            self.docs.push(file_doc(path.into(), changed));
        }
        id
    }

    /// Shows a file, adding it to the list if it's new there.
    pub fn open_file(&mut self, path: &Path, tx: &mut Tx) -> Result<(), String> {
        let (table, sheet) = Table::open(path)?;
        let id = id_of(&table.path);
        self.settle(tx);
        if let Some(i) = self.docs.iter().position(|d| d.id == id) {
            self.docs[i].modified = now_ms();
            // The list is in order of use.
            let doc = self.docs.remove(i);
            self.docs.insert(0, doc);
            self.open = match self.open {
                o if o == i => 0,
                o if o < i => o + 1,
                o => o,
            };
        } else {
            let mut doc = file_doc(table.path.clone(), now_ms());
            doc.sheet = sheet;
            doc.file.as_mut().expect("just made").table = Some(table);
            self.docs.insert(0, doc);
            self.open += 1;
            self.load_folders();
            self.forget_old_files();
        }
        store::save_files(&mut self.prefs, &self.docs);
        self.search.clear();
        self.select_doc(&id, tx);
        self.files_changed(tx);
        Ok(())
    }

    fn forget_old_files(&mut self) {
        let mut files = 0;
        let open = self.doc().id.clone();
        let folders = &self.folders;
        self.docs.retain(|d| {
            let kept = !d.is_file() || folders.of(&d.id).is_some();
            files += usize::from(!kept);
            kept || files <= RECENT || d.id == open
        });
        self.open = self.docs.iter().position(|d| d.id == open).unwrap_or(0);
    }

    /// Reads the file of the table about to be shown.
    pub fn load_shown(&mut self) {
        self.settings = Settings::load(self.folder().as_deref()).unwrap_or_else(|e| {
            self.trouble = Some(e);
            self.settings.clone()
        });
        let path = self.doc().file.as_ref().map(|f| f.path.clone());
        self.calc = Calc::default();
        self.calc.world = self.settings.world(path.clone());
        let Some(path) = path else { return };
        let i = self.open;
        if self.docs[i]
            .file
            .as_ref()
            .is_some_and(|f| f.table.is_none())
        {
            match Table::open(&path) {
                Ok((table, sheet)) => {
                    let doc = &mut self.docs[i];
                    doc.sheet = sheet;
                    doc.file.as_mut().expect("has a path").table = Some(table);
                }
                Err(e) => self.trouble = Some(e),
            }
        }
    }

    /// The folder whose settings apply to the open table.
    fn folder(&self) -> Option<PathBuf> {
        Some(self.doc().file.as_ref()?.path.parent()?.into())
    }

    /// Lets formulas read the app's tables by name, when any do.
    pub fn share_titles(&self) {
        let reads = |s: &Sheet| {
            s.cells()
                .values()
                .any(|c| c.is_formula() && c.input.contains('!'))
        };
        if !reads(self.sheet()) {
            return;
        }
        let titled = self
            .docs
            .iter()
            .rev()
            .filter(|d| !d.is_file())
            .map(|d| (d.title.trim().to_lowercase(), d.sheet.clone()))
            .collect();
        library::shared().set_titled(titled);
    }

    /// Notes what the open table came from, for [`watch`].
    pub fn watch_shown(&self) {
        let mut files = Vec::new();
        if let Some(f) = &self.doc().file {
            files.push(f.path.clone());
            files.push(view::path_of(&f.path));
        }
        files.extend(library::shared().files());
        files.extend(self.settings.rates.clone());
        files.extend(
            self.settings
                .project
                .clone()
                .or_else(|| Some(self.folder()?.join(PROJECT))),
        );
        files.extend(crate::files::project::config_file());
        files.extend(self.folders.stores.iter().cloned());
        let watched = files.into_iter().map(|f| (f.clone(), stamp(&f))).collect();
        *WATCHED.lock().unwrap_or_else(|e| e.into_inner()) = watched;
    }

    /// Takes in what other programs did to the files the window shows.
    pub fn files_changed(&mut self, tx: &mut Tx) {
        // Rows may move under a cell being typed in. The next look is soon enough.
        if self.editing.is_some() || self.hold.is_some() {
            return;
        }
        let i = self.open;
        let changed = self.docs[i]
            .file
            .as_ref()
            .and_then(|f| f.table.as_ref())
            .is_some_and(Table::is_changed);
        if changed {
            self.reload(i);
        }
        self.settings = match Settings::load(self.folder().as_deref()) {
            Ok(s) => s,
            Err(e) => {
                self.trouble = Some(e);
                self.settings.clone()
            }
        };
        locale::set(self.settings.locale);
        if self.folders.naming.is_none() {
            self.load_folders();
        }
        self.calc.world = self
            .settings
            .world(self.doc().file.as_ref().map(|f| f.path.clone()));
        library::shared().forget();
        self.recalc();
        self.band = grid::band(self);
        tx.instant();
    }

    /// Reads a file again. Edits here that it hasn't got yet are kept beside it.
    fn reload(&mut self, i: usize) {
        let unsaved = self.take_unsaved(i);
        let Some(FileDoc {
            table: Some(old), ..
        }) = &self.docs[i].file
        else {
            return;
        };
        if unsaved {
            let l = rune::LocalTime::at(now_ms());
            let when = format!(
                "{:04}-{:02}-{:02} {:02}.{:02}",
                l.year, l.month, l.day, l.hour, l.minute
            );
            self.trouble = Some(
                match old.save_aside(&self.docs[i].sheet, &self.calc, &when) {
                    Ok(p) => format!(
                        "Another program changed this file while you edited it. Your version is in {}.",
                        p.file_name().unwrap_or_default().to_string_lossy()
                    ),
                    Err(e) => e,
                },
            );
        }
        match Table::open(&old.path) {
            Ok((table, sheet)) => {
                let doc = &mut self.docs[i];
                let before = std::mem::replace(&mut doc.sheet, sheet);
                doc.undo.push((before, doc.sel));
                doc.redo.clear();
                doc.modified = now_ms();
                doc.file.as_mut().expect("has a table").table = Some(table);
                doc.select(doc.sel);
                if !unsaved {
                    self.trouble = None;
                }
                self.refit = true;
            }
            Err(e) => {
                self.trouble = Some(e);
                // Until it changes again, there is no more to say.
                if let Some(t) = self.docs[i].file.as_mut().and_then(|f| f.table.as_mut()) {
                    t.saw();
                }
            }
        }
    }

    /// Writes a file's edits to it.
    pub fn save_file(&mut self, i: usize) {
        let own;
        let calc = if i == self.open {
            &self.calc
        } else {
            own = self.results(i);
            &own
        };
        let doc = &mut self.docs[i];
        let Some(table) = doc.file.as_mut().and_then(|f| f.table.as_mut()) else {
            return;
        };
        if table.is_changed() {
            // The watcher will find both versions and keep them.
            return;
        }
        match table.save(&doc.sheet, calc) {
            Ok(_) => {
                table.settle(&mut doc.sheet);
                self.trouble = None;
            }
            Err(e) => self.trouble = Some(e),
        }
        self.watch_shown();
    }

    /// Works out a table that isn't on screen.
    pub fn results(&self, i: usize) -> Calc {
        let doc = &self.docs[i];
        let path = doc.file.as_ref().map(|f| f.path.clone());
        let mut calc = Calc::default();
        if let Ok(s) = Settings::load(path.as_deref().and_then(Path::parent)) {
            calc.world = s.world(path);
        }
        calc.run(&doc.sheet, now_serial());
        calc
    }

    /// Reads a listed file that hasn't been shown yet, for an agent that asks after it.
    pub fn read_listed(&mut self, i: usize) -> Result<(), String> {
        if let Some(f) = &mut self.docs[i].file
            && f.table.is_none()
        {
            let (table, sheet) = Table::open(&f.path)?;
            f.table = Some(table);
            self.docs[i].sheet = sheet;
        }
        Ok(())
    }

    /// The day whose exchange rates a total takes, and how to say so.
    pub fn rate_day(&self) -> (crate::engine::On, String) {
        match self.sheet().date_column() {
            Some(c) => {
                let name = self.calc.display(self.sheet(), Pos::new(c, 0));
                (
                    crate::engine::On::Column(c),
                    format!("at each row’s {name}"),
                )
            }
            None => (
                crate::engine::On::Day(now_serial().floor()),
                "at today’s rates".into(),
            ),
        }
    }

    /// The cells of a selection that are amounts, leaving out headings and totals when whole
    /// columns are selected.
    pub fn counted(&self, r: Rect) -> Rect {
        let sheet = self.sheet();
        if r.rows() < sheet.rows() || sheet.file.is_none() {
            return r;
        }
        let end = sheet.data().1;
        let first = u32::from(sheet.header).min(end.max(1) - 1);
        Rect::new(
            Pos::new(r.min.col, first),
            Pos::new(r.max.col, end.max(first + 1) - 1),
        )
    }
}

fn file_doc(path: PathBuf, modified: i64) -> Doc {
    let title = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let mut doc = Doc::new(id_of(&path), title, modified, Sheet::default());
    doc.file = Some(FileDoc { path, table: None });
    doc
}

/// The folder a file is in, with the home folder as `~`.
pub fn place(path: &Path) -> String {
    tilde(path.parent().unwrap_or(Path::new("/")))
}

pub fn tilde(dir: &Path) -> String {
    if let Some(home) = std::env::home_dir()
        && let Ok(rest) = dir.strip_prefix(&home)
    {
        return if rest.as_os_str().is_empty() {
            "~".into()
        } else {
            format!("~/{}", rest.display())
        };
    }
    dir.display().to_string()
}
