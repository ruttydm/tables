//! What the window shows, and the table-level things a person does: open, make, rename, undo.

use std::cell::Cell as StdCell;
use std::collections::BTreeSet;
use std::rc::Rc;

use rune::prefs::Prefs;
use rune::time::{SystemTime, UNIX_EPOCH};
use rune::{LocalTime, PopupMenuRequest, TextEdit, Tx};

use crate::edit::Editing;
use crate::engine::{Calc, Cell, Pos, Rect, Sheet, date};
#[cfg(not(target_arch = "wasm32"))]
use crate::files::project::Settings;
use crate::grid::{self, Band};
use crate::samples;
use crate::store::{self, Deleted, Doc, Selection};
use crate::swipe::Swipe;

pub const APP_ID: &str = "app.tables";
/// Seconds of quiet after an edit before it's written.
const SAVE_AFTER: f64 = 0.4;
const UNDO_LIMIT: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Popover {
    TextColor,
    Fill,
    /// The apps whose agents can work in the tables.
    #[cfg(unix)]
    Agents,
}

/// Cells on the clipboard, kept so a paste inside the app carries formulas and styles.
#[derive(Clone)]
pub struct Clip {
    /// The text also given to the system clipboard. Another app's copy replaces it there, and
    /// then this no longer applies.
    pub text: String,
    pub doc: String,
    pub rect: Rect,
    pub cells: Vec<Cell>,
    pub cut: bool,
}

/// What a held pointer is doing in the grid.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hold {
    Select,
    Columns,
    Rows,
    /// Writing a reference into the formula being edited.
    Point(Pos),
    Fill(Rect),
    Resize {
        col: u32,
        from: f32,
    },
}

pub struct App {
    pub docs: Vec<Doc>,
    /// Index into `docs` of the table on screen.
    pub open: usize,
    pub calc: Calc,
    pub editing: Option<Editing>,
    /// The text being edited in a cell or the formula bar.
    pub input: TextEdit,
    pub title: TextEdit,
    pub search: TextEdit,
    pub sidebar: bool,
    pub popover: Option<Popover>,
    /// A context menu on platforms without native ones.
    pub menu: Option<PopupMenuRequest>,
    pub swipe: Swipe,
    /// Deleted tables, newest first.
    pub deleted: Vec<Deleted>,
    /// The list shows the deleted tables instead.
    pub showing_deleted: bool,
    /// Tables deleted since the last edit, which Undo brings back, last one first.
    undeletes: Vec<String>,
    pub clip: Option<Clip>,
    pub hold: Option<Hold>,
    /// Return goes back to the column a run of Tabs began in.
    pub tab_from: Option<u32>,
    /// The grid's scroll offset, updated as it scrolls without redrawing the view.
    pub scroll: Rc<StdCell<[f32; 2]>>,
    /// The grid viewport's rect in the window.
    pub viewport: [f32; 4],
    /// The rows and columns currently drawn.
    pub band: Band,
    /// The rows that are higher than usual.
    pub tall: Rc<grid::Tall>,
    /// Named groups in the list of tables.
    pub folders: crate::folders::Folders,
    pub prefs: Prefs,
    /// The desktop's theme, where the window follows one.
    pub desktop: Option<crate::palette::Palette>,
    /// What marks a cell apart in a picture of what changed.
    pub marked: Rc<BTreeSet<Pos>>,
    /// Draws only the cells.
    pub picture: bool,
    /// Light or dark whatever the system is, for pictures.
    pub dark: Option<bool>,
    /// What is typed in the find bar, while it's open.
    pub find: Option<crate::find::Find>,
    /// Currency, rates and style for the open table.
    #[cfg(not(target_arch = "wasm32"))]
    pub settings: Settings,
    /// Something that went wrong with a file, to tell the person.
    pub trouble: Option<String>,
    /// Column widths are to be measured again.
    pub refit: bool,
    #[cfg(not(target_arch = "wasm32"))]
    pub link: crate::sync::Link,
    /// The way back to the window for work done beside it.
    #[cfg(not(target_arch = "wasm32"))]
    pub handle: Option<rune::AppHandle<App>>,
    #[cfg(unix)]
    pub connect: crate::connect::Connect,
    /// When unsaved edits are due to be written, on the window's clock.
    save_at: Option<f64>,
    /// The ids of the tables those edits are in.
    unsaved: Vec<String>,
}

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// The local date and time as a spreadsheet serial.
pub fn now_serial() -> f64 {
    let ms = now_ms();
    let offset = i64::from(LocalTime::at(ms).offset) * 1000;
    (ms + offset) as f64 / 86_400_000.0 + date::UNIX_EPOCH
}

impl App {
    pub fn launch() -> Self {
        #[cfg(not(target_arch = "wasm32"))]
        let trouble = match Settings::load(None) {
            Ok(s) => {
                crate::engine::locale::set(s.locale);
                None
            }
            Err(e) => Some(e),
        };
        let mut app = Self::with(Prefs::open(APP_ID));
        #[cfg(target_os = "linux")]
        {
            app.desktop = crate::omarchy::palette();
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            app.trouble = trouble;
            app.list_files();
            // Without the toolkit's own options.
            let named = rune::extra_args();
            let named = named.iter().filter(|a| !a.starts_with("--"));
            let mut tx = Tx::default();
            for file in named {
                if let Err(e) = app.open_file(file.as_ref(), &mut tx) {
                    app.trouble = Some(e);
                }
            }
        }
        #[cfg(target_arch = "wasm32")]
        app.show(0);
        app
    }

    pub fn with(mut prefs: Prefs) -> Self {
        let saved = store::load(&prefs);
        let deleted = store::load_deleted(&mut prefs, now_ms());
        let fresh = saved.is_none();
        let mut docs = saved.unwrap_or_else(|| samples::all(now_ms()));
        if docs.is_empty() {
            docs.push(Doc::new(
                "first".into(),
                String::new(),
                now_ms(),
                Sheet::default(),
            ));
        }
        docs.sort_by_key(|d| std::cmp::Reverse(d.modified));
        let mut app = Self {
            docs,
            open: 0,
            calc: Calc::default(),
            editing: None,
            input: TextEdit::new(""),
            title: TextEdit::new(""),
            search: TextEdit::new(""),
            sidebar: true,
            popover: None,
            menu: None,
            swipe: Swipe::default(),
            deleted,
            showing_deleted: false,
            undeletes: Vec::new(),
            clip: None,
            hold: None,
            tab_from: None,
            scroll: Rc::default(),
            viewport: [0.0, 0.0, 900.0, 700.0],
            band: Band::default(),
            tall: Rc::default(),
            folders: crate::folders::Folders::load(&prefs),
            prefs,
            desktop: None,
            marked: Rc::default(),
            picture: false,
            dark: None,
            find: None,
            #[cfg(not(target_arch = "wasm32"))]
            settings: Settings::plain(),
            trouble: None,
            refit: false,
            #[cfg(not(target_arch = "wasm32"))]
            link: Default::default(),
            #[cfg(not(target_arch = "wasm32"))]
            handle: None,
            #[cfg(unix)]
            connect: Default::default(),
            save_at: None,
            unsaved: Vec::new(),
        };
        if fresh {
            for doc in &app.docs {
                store::save(&mut app.prefs, doc);
            }
            store::save_ids(&mut app.prefs, &app.docs);
        }
        app.load_folders();
        #[cfg(not(target_arch = "wasm32"))]
        app.load_link();
        app.show(0);
        app
    }

    pub fn doc(&self) -> &Doc {
        &self.docs[self.open]
    }

    pub fn doc_mut(&mut self) -> &mut Doc {
        &mut self.docs[self.open]
    }

    pub fn sheet(&self) -> &Sheet {
        &self.doc().sheet
    }

    pub fn sel(&self) -> Selection {
        self.doc().sel
    }

    pub fn show(&mut self, i: usize) {
        self.open = i;
        #[cfg(not(target_arch = "wasm32"))]
        self.load_shown();
        self.refit = true;
        self.find = None;
        self.title = TextEdit::new(self.doc().title.clone());
        self.editing = None;
        self.popover = None;
        self.hold = None;
        self.tab_from = None;
        self.scroll.set([0.0, 0.0]);
        self.recalc();
        self.band = grid::band(self);
        self.unfold_shown();
    }

    pub fn recalc(&mut self) {
        let sheet = self.doc().sheet.clone();
        #[cfg(not(target_arch = "wasm32"))]
        self.share_titles();
        self.calc.run(&sheet, now_serial());
        #[cfg(not(target_arch = "wasm32"))]
        {
            if std::mem::take(&mut self.refit) && sheet.file.is_some() {
                let i = self.open;
                crate::open::fit(&mut self.docs[i].sheet, &self.calc);
            }
            self.watch_shown();
        }
        grid::measure(self);
        if let Some(f) = &mut self.find {
            f.stale();
        }
    }

    /// Whether a table has edits that aren't in its file yet, which are then no longer due.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn take_unsaved(&mut self, i: usize) -> bool {
        let id = &self.docs[i].id;
        let before = self.unsaved.len();
        self.unsaved.retain(|u| u != id);
        self.unsaved.len() < before
    }

    /// Runs one undoable change to the open table.
    pub fn change(&mut self, tx: &mut Tx, f: impl FnOnce(&mut Sheet)) {
        self.change_at(self.open, tx, f);
    }

    /// Runs one undoable change to the table at `i`, which then heads the list.
    pub fn change_at(&mut self, i: usize, tx: &mut Tx, f: impl FnOnce(&mut Sheet)) {
        let doc = &mut self.docs[i];
        let before = (doc.sheet.clone(), doc.sel);
        f(&mut doc.sheet);
        if doc.sheet == before.0 {
            return;
        }
        doc.select(doc.sel);
        doc.undo.push(before);
        if doc.undo.len() > UNDO_LIMIT {
            doc.undo.remove(0);
        }
        doc.redo.clear();
        self.touched_at(i, tx);
    }

    fn touched(&mut self, tx: &mut Tx) {
        self.touched_at(self.open, tx);
    }

    /// Marks a table edited now, which moves it to the top of the list.
    pub fn touched_at(&mut self, i: usize, tx: &mut Tx) {
        self.undeletes.clear();
        let mut doc = self.docs.remove(i);
        doc.modified = now_ms();
        if !self.unsaved.contains(&doc.id) {
            self.unsaved.push(doc.id.clone());
        }
        self.docs.insert(0, doc);
        if i == self.open {
            self.open = 0;
            self.recalc();
            self.band = grid::band(self);
        } else if i > self.open {
            self.open += 1;
        }
        let due = tx.clock() + SAVE_AFTER;
        self.save_at = Some(due);
        tx.wake_at(due);
    }

    pub fn undo(&mut self, tx: &mut Tx, redo: bool) {
        if !redo && let Some(id) = self.undeletes.pop() {
            self.showing_deleted = false;
            self.restore(&id, tx);
            return;
        }
        let doc = self.doc_mut();
        let (from, to) = if redo {
            (&mut doc.redo, &mut doc.undo)
        } else {
            (&mut doc.undo, &mut doc.redo)
        };
        let Some((sheet, sel)) = from.pop() else {
            return;
        };
        to.push((
            std::mem::replace(&mut doc.sheet, sheet),
            std::mem::replace(&mut doc.sel, sel),
        ));
        self.touched(tx);
        grid::reveal(self, self.sel().active, tx);
    }

    /// Writes unsaved edits once they are due. Runs every frame.
    pub fn poll(&mut self, clock: f64, tx: &mut Tx) -> bool {
        match self.save_at {
            Some(due) if clock >= due => self.save(),
            Some(due) => tx.wake_at(due),
            None => {}
        }
        self.poll_find(tx);
        self.poll_swipe(clock, tx)
    }

    pub fn save(&mut self) {
        if self.save_at.take().is_some() {
            for id in self.unsaved.clone() {
                let Some(i) = self.docs.iter().position(|d| d.id == id) else {
                    continue;
                };
                #[cfg(not(target_arch = "wasm32"))]
                if let Some(f) = &self.docs[i].file {
                    // One another program has changed waits until both versions are kept.
                    let waits = f
                        .table
                        .as_ref()
                        .is_some_and(crate::files::Table::is_changed);
                    if !waits {
                        self.save_file(i);
                    } else {
                        continue;
                    }
                }
                store::save(&mut self.prefs, &self.docs[i]);
                self.unsaved.retain(|u| *u != id);
            }
            store::save_ids(&mut self.prefs, &self.docs);
            #[cfg(not(target_arch = "wasm32"))]
            store::save_files(&mut self.prefs, &self.docs);
            #[cfg(not(target_arch = "wasm32"))]
            self.tables_saved();
        }
    }

    /// Leaves whatever is being edited, keeping it.
    pub fn settle(&mut self, tx: &mut Tx) {
        self.commit(tx);
        self.rename(tx);
        self.save();
    }

    pub fn select_doc(&mut self, id: &str, tx: &mut Tx) {
        self.swipe.close();
        if self.doc().id == id {
            return;
        }
        self.settle(tx);
        if let Some(i) = self.docs.iter().position(|d| d.id == id) {
            self.show(i);
            tx.scroll_to_instant(grid::SCROLLER, 0.0, 0.0);
            tx.blur();
            tx.instant();
        }
    }

    pub fn new_doc(&mut self, title: &str, sheet: Sheet, tx: &mut Tx) {
        self.swipe.close();
        self.settle(tx);
        self.search.clear();
        self.showing_deleted = false;
        self.add_doc(title, sheet);
        self.show(0);
        self.touched(tx);
        tx.scroll_to_instant(grid::SCROLLER, 0.0, 0.0);
        tx.blur();
        tx.instant();
    }

    /// Puts a new table at the top of the list, leaving the open one on screen.
    pub fn add_doc(&mut self, title: &str, sheet: Sheet) {
        let now = now_ms();
        let mut id = now;
        while self.docs.iter().any(|d| d.id == id.to_string()) {
            id += 1;
        }
        self.docs
            .insert(0, Doc::new(id.to_string(), title.into(), now, sheet));
        self.open += 1;
    }

    pub fn duplicate_doc(&mut self, id: &str, tx: &mut Tx) {
        self.settle(tx);
        let Some(i) = self.docs.iter().position(|d| d.id == id) else {
            return;
        };
        #[cfg(not(target_arch = "wasm32"))]
        if self.docs[i].is_file() {
            // The copy is one of the app's own tables.
            if let Err(e) = self.read_listed(i) {
                self.trouble = Some(e);
                return;
            }
            let sheet = crate::open::detached(&self.docs[i].sheet, &self.results(i));
            let title = self.docs[i].title.clone();
            let title = title.rsplit_once('.').map_or(title.as_str(), |(t, _)| t);
            self.new_doc(title, sheet, tx);
            return;
        }
        let d = &self.docs[i];
        let (title, sheet) = (format!("{} copy", d.title), d.sheet.clone());
        self.new_doc(&title, sheet, tx);
    }

    pub fn delete_doc(&mut self, id: &str, tx: &mut Tx) {
        self.swipe.close();
        self.settle(tx);
        if let Some(i) = self.docs.iter().position(|d| d.id == id) {
            if !self.docs[i].is_file() {
                self.undeletes.push(id.into());
            }
            self.remove_doc(i, tx);
            #[cfg(not(target_arch = "wasm32"))]
            self.tables_saved();
        }
    }

    /// Moves the table at `i` to the deleted ones.
    pub fn remove_doc(&mut self, i: usize, tx: &mut Tx) {
        let was_open = i == self.open;
        let doc = self.docs.remove(i);
        // A file only leaves the list; it is still on disk.
        if doc.is_file() {
            store::remove(&mut self.prefs, &doc.id);
        } else {
            self.deleted.insert(0, Deleted { doc, at: now_ms() });
            store::save_deleted(&mut self.prefs, &self.deleted);
        }
        self.load_folders();
        if self.docs.is_empty() {
            self.docs.push(Doc::new(
                now_ms().to_string(),
                String::new(),
                now_ms(),
                Sheet::default(),
            ));
            store::save(&mut self.prefs, &self.docs[0]);
        }
        store::save_ids(&mut self.prefs, &self.docs);
        #[cfg(not(target_arch = "wasm32"))]
        store::save_files(&mut self.prefs, &self.docs);
        if was_open {
            self.show(i.min(self.docs.len() - 1));
            tx.scroll_to_instant(grid::SCROLLER, 0.0, 0.0);
        } else if i < self.open {
            self.open -= 1;
        }
    }

    /// Puts a deleted table back in the list where its date places it, and opens it.
    pub fn restore(&mut self, id: &str, tx: &mut Tx) {
        let Some(k) = self.deleted.iter().position(|d| d.doc.id == id) else {
            return;
        };
        self.swipe.close();
        self.settle(tx);
        self.undeletes.retain(|u| u != id);
        let doc = self.deleted.remove(k).doc;
        store::save_deleted(&mut self.prefs, &self.deleted);
        if self.deleted.is_empty() {
            self.showing_deleted = false;
        }
        let i = (self.docs.iter())
            .position(|d| d.modified < doc.modified)
            .unwrap_or(self.docs.len());
        self.docs.insert(i, doc);
        self.load_folders();
        store::save_ids(&mut self.prefs, &self.docs);
        #[cfg(not(target_arch = "wasm32"))]
        self.tables_saved();
        self.show(i);
        tx.scroll_to_instant(grid::SCROLLER, 0.0, 0.0);
        tx.blur();
        tx.instant();
    }

    /// Deletes a deleted table for good.
    pub fn purge(&mut self, id: &str, _: &mut Tx) {
        self.swipe.close();
        self.undeletes.retain(|u| u != id);
        self.deleted.retain(|d| d.doc.id != id);
        store::remove(&mut self.prefs, id);
        store::save_deleted(&mut self.prefs, &self.deleted);
        if self.deleted.is_empty() {
            self.showing_deleted = false;
        }
    }

    /// Whether a table has edits still to be written.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn is_unsaved(&self, id: &str) -> bool {
        self.unsaved.iter().any(|u| u == id)
    }

    /// Whether the title field holds a name still being typed.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn is_renaming(&self) -> bool {
        self.title.text.trim() != self.doc().title
    }

    /// Replaces a table with a version from elsewhere, or adds it.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn take(&mut self, id: &str, saved: store::Saved) {
        let (title, modified) = (saved.title.clone(), saved.modified);
        let sheet = saved.sheet();
        let Some(i) = self.docs.iter().position(|d| d.id == id) else {
            // An edit elsewhere outlives deleting it here.
            if self.deleted.iter().any(|d| d.doc.id == id) {
                self.deleted.retain(|d| d.doc.id != id);
                self.undeletes.retain(|u| u != id);
                store::save_deleted(&mut self.prefs, &self.deleted);
            }
            let doc = Doc::new(id.into(), title, modified, sheet);
            store::save(&mut self.prefs, &doc);
            self.docs.push(doc);
            return;
        };
        if i == self.open && !self.is_renaming() {
            self.title = TextEdit::new(title.clone());
        }
        let doc = &mut self.docs[i];
        (doc.title, doc.modified) = (title, modified);
        doc.undo
            .push((std::mem::replace(&mut doc.sheet, sheet), doc.sel));
        doc.redo.clear();
        doc.select(doc.sel);
        store::save(&mut self.prefs, doc);
        if i == self.open {
            self.recalc();
            self.band = grid::band(self);
        }
    }

    /// Takes the title field's text as the open table's name.
    pub fn rename(&mut self, tx: &mut Tx) {
        if self.doc().is_file() {
            // A file's name is its own.
            self.title = TextEdit::new(self.doc().title.clone());
            return;
        }
        let title = self.title.text.trim().to_string();
        if title != self.doc().title {
            self.doc_mut().title = title;
            self.touched(tx);
        }
    }

    /// Names the table at `i`, unless the title field holds a name still being typed.
    pub fn rename_at(&mut self, i: usize, title: &str, tx: &mut Tx) -> Result<(), String> {
        if self.docs[i].is_file() {
            return Err("This table is a file. Rename the file instead.".into());
        }
        if i == self.open {
            if self.title.text.trim() != self.docs[i].title {
                return Err("The person is renaming this table. Try again shortly.".into());
            }
            self.title = TextEdit::new(title);
        }
        if self.docs[i].title != title {
            self.docs[i].title = title.into();
            self.touched_at(i, tx);
        }
        Ok(())
    }

    /// The tables that match the search, in list order.
    pub fn listed(&self) -> impl Iterator<Item = &Doc> {
        let q = self.search.text.trim().to_lowercase();
        let docs: Box<dyn Iterator<Item = &Doc>> = if self.showing_deleted {
            Box::new(self.deleted.iter().map(|d| &d.doc))
        } else {
            Box::new(self.docs.iter())
        };
        docs.filter(move |d| {
            q.is_empty()
                || d.title.to_lowercase().contains(&q)
                || (d.is_file() && self.label_of(d).to_lowercase().contains(&q))
                || (self.folders.of(&d.id)).is_some_and(|g| g.name.to_lowercase().contains(&q))
                || d.sheet
                    .cells()
                    .values()
                    .any(|c| c.input.to_lowercase().contains(&q))
        })
    }
}
