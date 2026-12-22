//! `tables folder`: which files stand together in the app's list.

use std::path::{Path, PathBuf};

use serde_json::json;

use super::Done;
use super::args::Args;
use super::look::print_json;
use super::text::{self, count};
use crate::app::APP_ID;
use crate::files::folders;
use crate::links::title_of;
use crate::store;

/// The settings that could name folders: around here, around some files, and around every file
/// the app lists.
fn stores(files: &[PathBuf]) -> Vec<PathBuf> {
    let here = std::path::absolute("x").unwrap_or_default();
    // Tests leave the folders of whoever runs them alone.
    let listed = if cfg!(test) {
        Vec::new()
    } else {
        store::load_files(&rune::prefs::Prefs::open(APP_ID))
    };
    let near = std::iter::once(here.as_path());
    folders::stores(
        near.chain(files.iter().map(PathBuf::as_path))
            .chain(listed.iter().map(|(f, _)| f.as_path())),
    )
}

pub fn run(a: &Args) -> Done {
    let Some(verb) = a.words.first() else {
        return list(a);
    };
    let name = (a.words.get(1).map(|n| n.trim()))
        .filter(|n| !n.is_empty())
        .ok_or("Which folder? For example: tables folder add Studio rent.csv")?;
    let files = |from: usize| {
        (a.words.iter().skip(from))
            .map(|f| {
                let path = Path::new(f);
                let found = path.canonicalize().ok().filter(|p| p.is_file());
                found.ok_or_else(|| format!("There is no file {f}."))
            })
            .collect::<Result<Vec<_>, _>>()
    };
    let missing = |known: Vec<folders::Folder>| {
        let all: Vec<String> = known.into_iter().map(|f| f.name).collect();
        let all = if all.is_empty() {
            "There are none yet".into()
        } else {
            format!("There are: {}", all.join(", "))
        };
        format!("There is no folder {name:?}. {all}.")
    };
    match verb.as_str() {
        "add" => {
            let files = files(2)?;
            if files.is_empty() {
                return Err("Which files go in it? A folder needs at least one.".into());
            }
            if let Some(f) = files.iter().find(|f| !crate::files::is_table(f)) {
                return Err(format!("{} isn’t a CSV or TSV file.", f.display()));
            }
            folders::put(name, &files)?;
            text::note(&format!("{} in {name}.", count(files.len(), "table")));
        }
        "remove" if a.words.len() > 2 => {
            // A file may have gone since, and still be named.
            let files: Vec<PathBuf> = (a.words[2..].iter())
                .map(|f| std::path::absolute(f).unwrap_or_else(|_| f.into()))
                .map(|f| f.canonicalize().unwrap_or(f))
                .collect();
            let known = folders::read(&stores(&files))?;
            let folder = known.iter().find(|f| folders::same(&f.name, name));
            let folder = folder.ok_or_else(|| missing(known.clone()))?;
            if let Some(f) = files.iter().find(|f| !folder.sheets.contains(f)) {
                return Err(format!("{} isn’t in {}.", f.display(), folder.name));
            }
            folders::take_out(&files)?;
            text::note(&format!(
                "Took {} out of {}. The files are untouched.",
                count(files.len(), "table"),
                folder.name
            ));
        }
        "remove" => {
            let stores = stores(&[]);
            if !folders::remove(&stores, name)? {
                return Err(missing(folders::read(&stores)?));
            }
            text::note(&format!("Removed {name}. Its files are untouched."));
        }
        "rename" => {
            let to = (a.words.get(2).map(|n| n.trim()))
                .filter(|n| !n.is_empty())
                .ok_or("What is its new name?")?;
            let stores = stores(&[]);
            if !folders::rename(&stores, name, to)? {
                return Err(missing(folders::read(&stores)?));
            }
            text::note(&format!("{name} is now {to}."));
        }
        _ => {
            return Err(format!(
                "There is no `tables folder {verb}`. Use add, remove or rename, or nothing to list them."
            ));
        }
    }
    Ok(0)
}

fn list(a: &Args) -> Done {
    let all = folders::read(&stores(&[]))?;
    if a.has("json") {
        let sheets = |f: &folders::Folder| {
            (f.sheets.iter())
                .map(|p| json!({"file": p, "title": title_of(p), "there": p.is_file()}))
                .collect::<Vec<_>>()
        };
        print_json(&json!(
            all.iter()
                .map(|f| json!({"name": f.name, "tables": sheets(f)}))
                .collect::<Vec<_>>()
        ));
        return Ok(0);
    }
    if all.is_empty() {
        text::note("There are no folders. Make one with: tables folder add NAME FILE…");
    }
    for f in &all {
        text::out(&format!("{}\n", text::bold(&f.name)));
        for p in &f.sheets {
            let shown = crate::open::tilde(p);
            let line = match title_of(p) {
                _ if !p.is_file() => format!("{shown}  (gone)"),
                Some(t) => format!("{t}  {}", text::dim(&shown)),
                None => shown,
            };
            text::out(&format!("  {line}\n"));
        }
    }
    Ok(0)
}
