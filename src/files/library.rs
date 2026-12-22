//! Other tables that formulas read: `'prices.csv'!B2`, or a table in the app by its title.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use super::project::{Settings, Stamp, stamp};
use super::{Table, view};
use crate::app::now_serial;
use crate::engine::eval::{Book, Books, Res};
use crate::engine::value::ErrorKind;
use crate::engine::{Calc, Sheet};

#[derive(Default)]
pub struct Library {
    /// The app's own tables, by lowercase title.
    titled: RefCell<HashMap<String, Sheet>>,
    read: RefCell<BTreeMap<String, Read>>,
    /// The tables being worked out now, to catch two that read each other.
    open: RefCell<Vec<String>>,
}

struct Read {
    /// The files it came from as they were, empty for one of the app's tables.
    from: Vec<(PathBuf, Stamp)>,
    book: Res<Rc<Book>>,
}

thread_local! {
    static SHARED: Rc<Library> = Rc::default();
}

pub fn shared() -> Rc<Library> {
    SHARED.with(Rc::clone)
}

impl Library {
    /// Tells formulas about the app's own tables as they are now.
    pub fn set_titled(&self, tables: HashMap<String, Sheet>) {
        *self.titled.borrow_mut() = tables;
        self.read.borrow_mut().clear();
    }

    /// The files formulas have read.
    pub fn files(&self) -> Vec<PathBuf> {
        let read = self.read.borrow();
        let all = read.values().flat_map(|r| r.from.iter());
        all.map(|(f, _)| f.clone()).collect()
    }

    pub fn forget(&self) {
        self.read.borrow_mut().clear();
    }

    fn load(&self, key: &str, file: Option<&Path>, sheet: Option<Sheet>) -> Res<Rc<Book>> {
        if self.open.borrow().iter().any(|k| k == key) {
            return Err(ErrorKind::Circular);
        }
        let (sheet, settings) = match (file, sheet) {
            (Some(f), _) => {
                let (_, sheet) = Table::open(f).map_err(|_| ErrorKind::Ref)?;
                (sheet, Settings::load(f.parent()))
            }
            (None, Some(s)) => (s, Settings::load(None)),
            (None, None) => return Err(ErrorKind::Ref),
        };
        let mut calc = Calc::default();
        if let Ok(s) = settings {
            calc.world = s.world(file.map(Path::to_path_buf));
        }
        self.open.borrow_mut().push(key.into());
        calc.run(&sheet, now_serial());
        self.open.borrow_mut().pop();
        Ok(Rc::new(Book { sheet, calc }))
    }
}

impl Books for Library {
    fn open(&self, name: &str, from: Option<&PathBuf>) -> Res<Rc<Book>> {
        let dir = from.and_then(|f| f.parent());
        let near = |name: &str| dir.map_or_else(|| PathBuf::from(name), |d| d.join(name));
        let file = [near(name), near(&format!("{name}.csv"))]
            .into_iter()
            .filter(|f| from.is_some() || f.is_absolute())
            .find(|f| f.is_file())
            .and_then(|f| f.canonicalize().ok());
        let sheet = match &file {
            Some(_) => None,
            None => self
                .titled
                .borrow()
                .get(&name.trim().to_lowercase())
                .cloned(),
        };
        let key = match &file {
            Some(f) => f.to_string_lossy().into_owned(),
            None => format!("title:{}", name.trim().to_lowercase()),
        };
        if let Some(r) = self.read.borrow().get(&key)
            && r.from.iter().all(|(f, s)| stamp(f) == *s)
            && !self.open.borrow().contains(&key)
        {
            return r.book.clone();
        }
        let stamps = file
            .iter()
            .flat_map(|f| [f.clone(), view::path_of(f)])
            .map(|f| (f.clone(), stamp(&f)))
            .collect();
        let book = self.load(&key, file.as_deref(), sheet);
        if !matches!(book, Err(ErrorKind::Circular)) {
            let read = Read {
                from: stamps,
                book: book.clone(),
            };
            self.read.borrow_mut().insert(key, read);
        }
        book
    }
}
