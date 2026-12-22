//! Folders in the list of tables: named groups of files that belong together, wherever each is
//! on disk. A project's are in its `.tables.toml`, for everyone who opens its files; those of
//! other files are in the person's own settings.

use std::path::{Path, PathBuf};

use serde::Deserialize;
use toml_edit::{Array, ArrayOfTables, DocumentMut, Item, Table, value};

use super::project::{self, folders_in, home, project_file};

/// A folder as written: its name, and its files relative to the settings.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Kept {
    pub name: String,
    pub sheets: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Folder {
    pub name: String,
    pub sheets: Vec<PathBuf>,
}

pub fn same(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

/// The person's own settings. Tests leave those of whoever runs them alone.
fn config_file() -> Option<PathBuf> {
    project::config_file().filter(|_| !cfg!(test))
}

/// Where the folder of a file is noted: its project's settings, or else the person's.
fn store(file: &Path) -> Result<PathBuf, String> {
    (file.parent().and_then(project_file))
        .or_else(config_file)
        .ok_or_else(|| "There is no home folder to keep settings in.".into())
}

/// Every place that could name a folder for some files.
pub fn stores<'a>(files: impl IntoIterator<Item = &'a Path>) -> Vec<PathBuf> {
    let mut dirs: Vec<&Path> = files.into_iter().filter_map(Path::parent).collect();
    dirs.sort();
    dirs.dedup();
    let mut out: Vec<PathBuf> = dirs.into_iter().filter_map(project_file).collect();
    out.sort();
    out.dedup();
    out.extend(config_file());
    out
}

/// Adds folders to others, putting ones of the same name together.
pub fn merge(into: &mut Vec<Folder>, more: Vec<Folder>) {
    for f in more {
        match into.iter_mut().find(|g| same(&g.name, &f.name)) {
            Some(g) => {
                for s in f.sheets {
                    if !g.sheets.contains(&s) {
                        g.sheets.push(s);
                    }
                }
            }
            None => into.push(f),
        }
    }
}

/// The folders in some settings together.
pub fn read(stores: &[PathBuf]) -> Result<Vec<Folder>, String> {
    let mut out = Vec::new();
    for file in stores {
        let dir = file.parent().unwrap_or(Path::new("/"));
        let kept = folders_in(file)?.into_iter().map(|k| Folder {
            name: k.name.trim().into(),
            sheets: (k.sheets.iter())
                .map(|s| dir.join(home(s)))
                .map(|p| p.canonicalize().unwrap_or(p))
                .collect(),
        });
        merge(&mut out, kept.filter(|f| !f.name.is_empty()).collect());
    }
    Ok(out)
}

/// How a file is named in settings: from their folder, or from the home folder.
fn written(file: &Path, store: &Path) -> String {
    let near = |dir: &Path| {
        let rest = file.strip_prefix(dir).ok()?;
        Some(rest.to_string_lossy().replace('\\', "/"))
    };
    let dir = store.parent().and_then(|d| d.canonicalize().ok());
    if let Some(s) = dir.and_then(|d| near(&d)) {
        return s;
    }
    match std::env::home_dir().and_then(|h| near(&h)) {
        Some(s) => format!("~/{s}"),
        None => file.to_string_lossy().into_owned(),
    }
}

fn name_of(t: &Table) -> &str {
    t.get("name").and_then(Item::as_str).unwrap_or_default()
}

fn sheets_of(t: &Table) -> Vec<String> {
    let all = t.get("sheets").and_then(Item::as_array);
    (all.into_iter().flatten())
        .filter_map(|v| Some(v.as_str()?.to_string()))
        .collect()
}

fn set_sheets(t: &mut Table, sheets: &[String]) {
    let mut all: Array = sheets.iter().collect();
    if sheets.len() > 1 {
        // A line for each, so that a change to one is a change to one line.
        for v in all.iter_mut() {
            v.decor_mut().set_prefix("\n  ");
        }
        all.set_trailing("\n");
        all.set_trailing_comma(true);
    }
    t["sheets"] = value(all);
}

/// Changes the folders in one settings file and leaves the rest of it as it is.
fn edit<R>(file: &Path, f: impl FnOnce(&mut ArrayOfTables) -> R) -> Result<R, String> {
    let wrong = |e: String| format!("{}: {e}", file.display());
    let text = match std::fs::read_to_string(file) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(wrong(e.to_string())),
    };
    let mut doc: DocumentMut = text.parse().map_err(|e| wrong(format!("{e}")))?;
    let item = (doc.entry("folder")).or_insert(Item::ArrayOfTables(ArrayOfTables::new()));
    let all = (item.as_array_of_tables_mut())
        .ok_or_else(|| wrong("folder has to be written as [[folder]].".into()))?;
    let out = f(all);
    // One without sheets has nothing to show.
    all.retain(|t| !sheets_of(t).is_empty());
    if all.is_empty() {
        doc.remove("folder");
    }
    let now = doc.to_string();
    if now != text {
        super::replace(file, now.as_bytes()).map_err(|e| wrong(e.to_string()))?;
    }
    Ok(out)
}

/// Takes files out of the folders they are in.
pub fn take_out(files: &[PathBuf]) -> Result<bool, String> {
    let mut found = false;
    for store in stores(files.iter().map(PathBuf::as_path)) {
        found |= drop_from(&store, files)?;
    }
    Ok(found)
}

/// The same for the folders in one settings file.
fn drop_from(store: &Path, files: &[PathBuf]) -> Result<bool, String> {
    if !store.is_file() {
        return Ok(false);
    }
    let dir = store.parent().unwrap_or(Path::new("/"));
    edit(store, |all| {
        let mut found = false;
        for t in all.iter_mut() {
            let before = sheets_of(t);
            let mut after = before.clone();
            after.retain(|s| {
                let p = dir.join(home(s));
                !files.contains(&p.canonicalize().unwrap_or(p))
            });
            if after != before {
                found = true;
                set_sheets(t, &after);
            }
        }
        found
    })
}

/// Puts files at the end of a folder, which is made when it's new. A file is in one folder at
/// most.
pub fn put(name: &str, files: &[PathBuf]) -> Result<(), String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("A folder needs a name.".into());
    }
    let mut to: Vec<(PathBuf, Vec<String>)> = Vec::new();
    for f in files {
        let store = store(f)?;
        let sheet = written(f, &store);
        match to.iter_mut().find(|(s, _)| *s == store) {
            Some((_, all)) => all.push(sheet),
            None => to.push((store, vec![sheet])),
        }
    }
    // One may be noted elsewhere from before its project had settings.
    for other in stores(files.iter().map(PathBuf::as_path)) {
        if !to.iter().any(|(s, _)| *s == other) {
            drop_from(&other, files)?;
        }
    }
    // Where a folder stands stays the same when the last of its files is only moved within it.
    for (store, sheets) in &to {
        edit(store, |all| {
            if !all.iter().any(|t| same(name_of(t), name)) {
                let mut t = Table::new();
                t["name"] = value(name);
                all.push(t);
            }
            for t in all.iter_mut() {
                let mut now = sheets_of(t);
                now.retain(|s| !sheets.contains(s));
                if same(name_of(t), name) {
                    now.extend(sheets.iter().cloned());
                }
                if now != sheets_of(t) {
                    set_sheets(t, &now);
                }
            }
        })?;
    }
    Ok(())
}

/// Gives a folder another name in every place that has it. Taking the name of another one puts
/// the two together.
pub fn rename(stores: &[PathBuf], from: &str, to: &str) -> Result<bool, String> {
    let mut found = false;
    for store in stores.iter().filter(|s| s.is_file()) {
        found |= edit(store, |all| {
            let mut found = false;
            for t in all.iter_mut().filter(|t| same(name_of(t), from)) {
                t["name"] = value(to.trim());
                found = true;
            }
            found
        })?;
    }
    Ok(found)
}

/// Takes a folder away. Its files stay where they are, and in the list.
pub fn remove(stores: &[PathBuf], name: &str) -> Result<bool, String> {
    let mut found = false;
    for store in stores.iter().filter(|s| s.is_file()) {
        found |= edit(store, |all| {
            let before = all.len();
            all.retain(|t| !same(name_of(t), name));
            all.len() < before
        })?;
    }
    Ok(found)
}
