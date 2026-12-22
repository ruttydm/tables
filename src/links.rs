//! Where a cell leads: the table a formula takes its number from, or the file or page a column of
//! links names. Following one opens it here.

#[cfg(not(target_arch = "wasm32"))]
use std::path::{Path, PathBuf};

use rune::Tx;

use crate::app::App;
use crate::engine::look::Show;
use crate::engine::{Pos, Value, parse};

#[derive(Clone, Debug, PartialEq)]
pub enum To {
    /// One of the tables in the list.
    Listed(String),
    #[cfg(not(target_arch = "wasm32"))]
    File(PathBuf),
    Page(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Lead {
    /// What a person would call it.
    pub name: String,
    pub to: To,
}

/// The title a file's view gives it, looked up again only when that has changed.
#[cfg(not(target_arch = "wasm32"))]
pub fn title_of(path: &Path) -> Option<String> {
    use crate::files::project::{Stamp, stamp};
    use crate::files::view::{View, path_of};
    use std::cell::RefCell;
    use std::collections::HashMap;
    thread_local! {
        static SEEN: RefCell<HashMap<PathBuf, (Stamp, Option<String>)>> = RefCell::default();
    }
    let side = path_of(path);
    let now = stamp(&side);
    now?;
    if let Some((then, title)) = SEEN.with_borrow(|s| s.get(&side).cloned())
        && then == now
    {
        return title;
    }
    let text = std::fs::read_to_string(&side).ok();
    let title = text.and_then(|t| View::parse(&t).ok()?.title);
    SEEN.with_borrow_mut(|s| s.insert(side, (now, title.clone())));
    title
}

/// The file's own name, for one without a title.
#[cfg(not(target_arch = "wasm32"))]
pub fn name_of(path: &Path) -> String {
    title_of(path).unwrap_or_else(|| {
        let name = path.file_name().unwrap_or_default();
        name.to_string_lossy().into_owned()
    })
}

impl App {
    /// What `text` names: a page, a file beside this one, or a table by its title.
    pub fn lead_to(&self, text: &str) -> Option<Lead> {
        let text = text.trim();
        if text.is_empty() {
            return None;
        }
        if let Some(rest) = ["https://", "http://"]
            .iter()
            .find_map(|s| text.strip_prefix(s))
        {
            let short = rest.trim_start_matches("www.").trim_end_matches('/');
            return Some(Lead {
                name: short.into(),
                to: To::Page(text.into()),
            });
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let dir = self.doc().file.as_ref().and_then(|f| f.path.parent());
            let near = |name: &str| dir.map_or_else(|| PathBuf::from(name), |d| d.join(name));
            let found = [near(text), near(&format!("{text}.csv"))]
                .into_iter()
                .filter(|f| dir.is_some() || f.is_absolute())
                .find(|f| f.is_file());
            if let Some(path) = found.and_then(|f| f.canonicalize().ok()) {
                return Some(Lead {
                    name: name_of(&path),
                    to: To::File(path),
                });
            }
        }
        let own = self
            .docs
            .iter()
            .find(|d| !d.is_file() && d.title.trim().eq_ignore_ascii_case(text))?;
        Some(Lead {
            name: own.title.clone(),
            to: To::Listed(own.id.clone()),
        })
    }

    /// Whether a cell is drawn as a link.
    pub fn is_link(&self, p: Pos) -> bool {
        let sheet = self.sheet();
        let k = sheet.look.columns.get(&p.col);
        k.is_some_and(|k| k.show == Some(Show::Links))
            && p.row >= u32::from(sheet.header)
            && p.row < sheet.data().1
    }

    /// Where a cell leads: what it links to, or the other table its formula reads.
    pub fn lead(&self, p: Pos) -> Option<Lead> {
        if self.is_link(p)
            && let Value::Text(s) = self.calc.value(p)
        {
            return self.lead_to(&s);
        }
        let from = self.calc.spilled_from(p).unwrap_or(p);
        let cell = self.sheet().cell(from).filter(|c| c.is_formula())?;
        let books = parse::books(&cell.input);
        books.iter().find_map(|b| self.lead_to(b))
    }

    pub fn follow(&mut self, to: &To, tx: &mut Tx) {
        match to {
            To::Listed(id) => self.select_doc(id, tx),
            #[cfg(not(target_arch = "wasm32"))]
            To::File(path) if crate::files::is_table(path) => {
                if let Err(e) = self.open_file(path, tx) {
                    self.trouble = Some(e);
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            To::File(path) => {
                if let Err(e) = tx.open_path(path) {
                    self.trouble = Some(format!("Can’t open {}: {e}", path.display()));
                }
            }
            To::Page(url) => {
                if let Err(e) = tx.open_url(url) {
                    self.trouble = Some(format!("Can’t open {url}: {e}"));
                }
            }
        }
    }
}
