//! Folders in the list of tables: a name over the ones that belong together. Which files are in
//! them is written in settings files, so that commands and other people's copies agree. The
//! app's own tables, and which folders are open, are only known here.

use std::collections::BTreeSet;

use rune::prefs::Prefs;
use rune::{TextEdit, Tx};

use crate::app::App;
use crate::store::Doc;

const OWN: &str = "folders.own";
const CLOSED: &str = "folders.closed";
/// The field that names a folder.
pub const NAME: &str = "folder-name";

/// A table on its way to a folder.
pub struct Dragged(pub String);

#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub name: String,
    /// The ids of its tables.
    pub docs: Vec<String>,
}

#[derive(Default)]
pub struct Folders {
    pub all: Vec<Group>,
    /// The app's own tables, by folder.
    own: Vec<(String, Vec<String>)>,
    closed: BTreeSet<String>,
    /// The folder being named, and the name so far.
    pub naming: Option<(String, TextEdit)>,
    /// The folder a table is being dragged over; empty for the tables in none.
    pub over: Option<String>,
    /// The settings files they came from.
    #[cfg(not(target_arch = "wasm32"))]
    pub stores: Vec<std::path::PathBuf>,
}

fn same(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

impl Folders {
    pub fn load(prefs: &Prefs) -> Self {
        let read = |key: &str| prefs.get::<String>(key).unwrap_or_default();
        Self {
            own: serde_json::from_str(&read(OWN)).unwrap_or_default(),
            closed: serde_json::from_str(&read(CLOSED)).unwrap_or_default(),
            ..Self::default()
        }
    }

    fn save(&self, prefs: &mut Prefs) {
        let mut write = |key: &str, json: serde_json::Result<String>| {
            if let Ok(json) = json {
                prefs.set(key, &json).ok();
            }
        };
        write(OWN, serde_json::to_string(&self.own));
        write(CLOSED, serde_json::to_string(&self.closed));
    }

    /// The folder a table is in.
    pub fn of(&self, id: &str) -> Option<&Group> {
        self.all.iter().find(|g| g.docs.iter().any(|d| d == id))
    }

    pub fn is_closed(&self, name: &str) -> bool {
        self.closed.contains(&name.to_lowercase())
    }

    fn take_own(&mut self, id: &str) {
        for (_, ids) in &mut self.own {
            ids.retain(|i| i != id);
        }
        self.own.retain(|(_, ids)| !ids.is_empty());
    }
}

impl App {
    /// Reads the folders again, and lists the files in them.
    pub fn load_folders(&mut self) {
        let mut all: Vec<Group> = Vec::new();
        #[cfg(not(target_arch = "wasm32"))]
        {
            use crate::files::folders;
            let files = self
                .docs
                .iter()
                .filter_map(|d| Some(&*d.file.as_ref()?.path));
            let stores = folders::stores(files);
            match folders::read(&stores) {
                Ok(found) => {
                    for f in found {
                        let docs: Vec<String> = (f.sheets.iter())
                            .filter(|p| p.is_file())
                            .map(|p| self.list_file(p))
                            .collect();
                        if !docs.is_empty() {
                            all.push(Group { name: f.name, docs });
                        }
                    }
                }
                Err(e) => {
                    // As they were, until the file reads again.
                    self.trouble = Some(e);
                    self.folders.stores = stores;
                    return;
                }
            }
            self.folders.stores = stores;
        }
        for (name, ids) in &self.folders.own {
            let here = ids
                .iter()
                .filter(|id| self.docs.iter().any(|d| d.id == **id));
            let here: Vec<String> = here.cloned().collect();
            match all.iter_mut().find(|g| same(&g.name, name)) {
                Some(g) => g.docs.extend(here),
                None if here.is_empty() => {}
                None => all.push(Group {
                    name: name.clone(),
                    docs: here,
                }),
            }
        }
        self.folders.all = all;
    }

    /// What a table is called in the list.
    pub fn label_of(&self, d: &Doc) -> String {
        let open = d.id == self.doc().id;
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(f) = &d.file {
            // One that has been read may have a newer title than its file.
            let title = match &f.table {
                Some(_) => Some(d.sheet.look.title.clone()).filter(|t| !t.is_empty()),
                None => crate::links::title_of(&f.path),
            };
            return title.unwrap_or_else(|| d.title.clone());
        }
        let title = if open {
            self.title.text.trim()
        } else {
            d.title.as_str()
        };
        if title.is_empty() { "Untitled" } else { title }.into()
    }

    /// Opens or closes a folder.
    pub fn fold(&mut self, name: &str) {
        let key = name.to_lowercase();
        if !self.folders.closed.remove(&key) {
            self.folders.closed.insert(key);
        }
        self.folders.save(&mut self.prefs);
    }

    /// Opens the folder of the table on screen.
    pub fn unfold_shown(&mut self) {
        let id = &self.docs[self.open].id;
        let Some(name) = self.folders.of(id).map(|g| g.name.to_lowercase()) else {
            return;
        };
        if self.folders.closed.remove(&name) {
            self.folders.save(&mut self.prefs);
        }
    }

    /// Puts a table in a folder, or in none.
    pub fn move_to(&mut self, id: &str, folder: Option<&str>) {
        self.folders.over = None;
        let now = self.folders.of(id).map(|g| g.name.clone());
        let stays = match (&now, folder) {
            (Some(a), Some(b)) => same(a, b),
            (a, b) => a.is_none() && b.is_none(),
        };
        let Some(d) = self.docs.iter().find(|d| d.id == id).filter(|_| !stays) else {
            return;
        };
        if d.is_file() {
            #[cfg(not(target_arch = "wasm32"))]
            {
                use crate::files::folders;
                let path = d.file.as_ref().map(|f| f.path.clone());
                let files: Vec<_> = path.into_iter().collect();
                let done = match folder {
                    Some(name) => folders::put(name, &files),
                    None => folders::take_out(&files).map(drop),
                };
                if let Err(e) = done {
                    self.trouble = Some(e);
                }
            }
        } else {
            self.folders.take_own(id);
            if let Some(name) = folder {
                let own = &mut self.folders.own;
                match own.iter_mut().find(|(n, _)| same(n, name)) {
                    Some((_, ids)) => ids.push(id.into()),
                    None => own.push((name.into(), vec![id.into()])),
                }
            }
            self.folders.save(&mut self.prefs);
        }
        self.load_folders();
        #[cfg(not(target_arch = "wasm32"))]
        self.watch_shown();
    }

    /// Makes a folder for a table, and asks for its name.
    pub fn new_folder(&mut self, id: &str, tx: &mut Tx) {
        let taken = |n: &str| self.folders.all.iter().any(|g| same(&g.name, n));
        let name = std::iter::once("New Folder".to_string())
            .chain((2..).map(|i| format!("New Folder {i}")))
            .find(|n| !taken(n))
            .expect("there is always another number");
        self.move_to(id, Some(&name));
        self.name_folder(&name, tx);
    }

    pub fn name_folder(&mut self, name: &str, tx: &mut Tx) {
        if self.folders.all.iter().any(|g| g.name == name) {
            let mut text = TextEdit::new(name.to_string());
            text.set_selection(0, name.len());
            self.folders.naming = Some((name.into(), text));
            tx.focus(NAME, false);
        }
    }

    /// Takes the name typed for a folder.
    pub fn named_folder(&mut self, keep: bool) {
        let Some((from, to)) = self.folders.naming.take() else {
            return;
        };
        let to = to.text.trim().to_string();
        if !keep || to.is_empty() || to == from {
            return;
        }
        for (name, _) in &mut self.folders.own {
            if same(name, &from) {
                *name = to.clone();
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Err(e) = crate::files::folders::rename(&self.folders.stores, &from, &to) {
            self.trouble = Some(e);
        }
        if self.folders.closed.remove(&from.to_lowercase()) {
            self.folders.closed.insert(to.to_lowercase());
        }
        self.folders.save(&mut self.prefs);
        self.load_folders();
        #[cfg(not(target_arch = "wasm32"))]
        self.watch_shown();
    }

    /// Takes a folder away and leaves its tables in the list.
    pub fn remove_folder(&mut self, name: &str) {
        self.folders.own.retain(|(n, _)| !same(n, name));
        #[cfg(not(target_arch = "wasm32"))]
        if let Err(e) = crate::files::folders::remove(&self.folders.stores, name) {
            self.trouble = Some(e);
        }
        self.folders.closed.remove(&name.to_lowercase());
        self.folders.save(&mut self.prefs);
        self.load_folders();
        #[cfg(not(target_arch = "wasm32"))]
        self.watch_shown();
    }

    /// Shows the next or previous table of the same folder, or of those in none.
    pub fn go_beside(&mut self, back: bool, tx: &mut Tx) {
        let id = &self.doc().id;
        let ids: Vec<String> = match self.folders.of(id) {
            Some(g) => g.docs.clone(),
            None => (self.docs.iter().map(|d| d.id.clone()))
                .filter(|id| self.folders.of(id).is_none())
                .collect(),
        };
        let Some(at) = ids.iter().position(|i| i == id) else {
            return;
        };
        let step = if back { ids.len() - 1 } else { 1 };
        let to = ids[(at + step) % ids.len()].clone();
        self.select_doc(&to, tx);
    }
}
