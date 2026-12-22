//! `tables diff`: what changed between two versions of a file, by row and column rather than by
//! line.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::process::Command;

use serde_json::{Value as Json, json};

use super::Done;
use super::args::Args;
use super::look::print_json;
use super::table_word;
use super::text::{self, count};
use crate::files::csv::Csv;

/// A version of a table as text.
struct Version {
    heads: Vec<String>,
    /// Without headings.
    rows: Vec<Vec<String>>,
}

pub struct Changed {
    /// Row in the new version, column in it, and what it said before.
    pub cells: Vec<(usize, usize, String, String)>,
    pub added: Vec<usize>,
    /// The old rows that are gone.
    pub removed: Vec<Vec<String>>,
    pub moved: bool,
    pub new_columns: Vec<String>,
    pub old_columns: Vec<String>,
    heads: Vec<String>,
    rows: Vec<Vec<String>>,
}

impl Changed {
    pub fn is_empty(&self) -> bool {
        self.cells.is_empty()
            && self.added.is_empty()
            && self.removed.is_empty()
            && !self.moved
            && self.new_columns.is_empty()
            && self.old_columns.is_empty()
    }
}

fn read(bytes: &[u8]) -> Result<Version, String> {
    let csv = Csv::read(bytes, None)?;
    let mut rows = (0..csv.rows()).map(|i| csv.row(i));
    Ok(Version {
        heads: rows.next().unwrap_or_default(),
        rows: rows.collect(),
    })
}

/// A file as of a commit.
pub fn at_revision(file: &Path, revision: &str) -> Result<Vec<u8>, String> {
    let full = file
        .canonicalize()
        .map_err(|e| format!("Can’t open {}: {e}", file.display()))?;
    let (dir, name) = (
        full.parent().unwrap_or(Path::new("/")),
        full.file_name().unwrap_or_default().to_string_lossy(),
    );
    if revision.starts_with('-') {
        return Err(format!("{revision:?} isn’t a revision."));
    }
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["show", &format!("{revision}:./{name}")])
        .output()
        .map_err(|e| format!("Can’t run git: {e}"))?;
    if out.status.success() {
        return Ok(out.stdout);
    }
    let why = String::from_utf8_lossy(&out.stderr);
    if why.contains("exists on disk, but not in") || why.contains("does not exist in") {
        return Err(format!(
            "{name} isn’t in {revision}: the whole file is new."
        ));
    }
    Err(format!(
        "Can’t read {name} at {revision}: {}",
        why.trim().trim_start_matches("fatal: ")
    ))
}

/// The columns of `new` in `old`, by heading.
fn columns(old: &[String], new: &[String]) -> Vec<Option<usize>> {
    let mut taken = HashSet::new();
    new.iter()
        .map(|h| {
            let i = old
                .iter()
                .enumerate()
                .position(|(i, o)| o == h && !taken.contains(&i))?;
            taken.insert(i);
            Some(i)
        })
        .collect()
}

/// A column whose values name rows: filled and different in every one, in both versions.
fn key(old: &Version, new: &Version, from: &[Option<usize>]) -> Option<(usize, usize)> {
    let unique = |rows: &[Vec<String>], c: usize| {
        let mut seen = HashSet::new();
        rows.iter()
            .all(|r| r.get(c).is_some_and(|v| !v.is_empty() && seen.insert(v)))
    };
    let named = |c: usize| {
        let h = new.heads[c].to_lowercase();
        h == "id" || h.ends_with("_id") || h.ends_with(" id") || h == "key" || h == "name"
    };
    let pairs: Vec<(usize, usize)> = from
        .iter()
        .enumerate()
        .filter_map(|(c, o)| Some((c, (*o)?)))
        .collect();
    let good = |(c, o): &&(usize, usize)| unique(&new.rows, *c) && unique(&old.rows, *o);
    pairs
        .iter()
        .filter(|(c, _)| named(*c))
        .find(good)
        .or_else(|| pairs.first().filter(good))
        .copied()
}

pub fn compare(old: &[u8], new: &[u8]) -> Result<Changed, String> {
    let (old, new) = (read(old)?, read(new)?);
    let from = columns(&old.heads, &new.heads);
    let view = |row: &[String]| -> Vec<String> {
        // An old row in the order of the new columns.
        from.iter()
            .map(|c| c.and_then(|c| row.get(c)).cloned().unwrap_or_default())
            .collect()
    };
    let wide = |row: &Vec<String>| {
        let mut r = row.clone();
        r.resize(new.heads.len().max(r.len()), String::new());
        for (c, f) in from.iter().enumerate() {
            if f.is_none() {
                r[c].clear();
            }
        }
        r
    };
    let olds: Vec<Vec<String>> = old.rows.iter().map(|r| view(r)).collect();
    let news: Vec<Vec<String>> = new.rows.iter().map(wide).collect();

    let mut pair: Vec<Option<usize>> = vec![None; news.len()];
    let mut taken = vec![false; olds.len()];
    if let Some((c, _)) = key(&old, &new, &from) {
        let by: HashMap<&str, usize> = olds
            .iter()
            .enumerate()
            .map(|(i, r)| (r[c].as_str(), i))
            .collect();
        for (i, r) in news.iter().enumerate() {
            if let Some(j) = by.get(r[c].as_str()) {
                (pair[i], taken[*j]) = (Some(*j), true);
            }
        }
    } else {
        let mut same: HashMap<&Vec<String>, Vec<usize>> = HashMap::new();
        for (j, r) in olds.iter().enumerate().rev() {
            same.entry(r).or_default().push(j);
        }
        for (i, r) in news.iter().enumerate() {
            if let Some(j) = same.get_mut(r).and_then(Vec::pop) {
                (pair[i], taken[j]) = (Some(j), true);
            }
        }
    }
    // Rows left between two that match are the same ones edited, if they are alike.
    let alike = |a: &[String], b: &[String]| {
        let filled = a
            .iter()
            .zip(b)
            .filter(|(a, b)| !a.is_empty() || !b.is_empty());
        let (mut n, mut same) = (0, 0);
        for (a, b) in filled {
            n += 1;
            same += usize::from(a == b);
        }
        same * 2 >= n
    };
    let mut next = 0;
    for i in 0..news.len() {
        if let Some(j) = pair[i] {
            next = j + 1;
            continue;
        }
        let found = (next..olds.len())
            .take_while(|j| !taken[*j])
            .find(|j| alike(&olds[*j], &news[i]));
        if let Some(j) = found {
            (pair[i], taken[j], next) = (Some(j), true, j + 1);
        }
    }

    let mut cells = Vec::new();
    for (i, j) in pair
        .iter()
        .enumerate()
        .filter_map(|(i, j)| Some((i, (*j)?)))
    {
        for (c, f) in from.iter().enumerate() {
            let (was, is) = (&olds[j][c], &news[i][c]);
            if f.is_some() && was != is {
                cells.push((i, c, was.clone(), is.clone()));
            }
        }
    }
    let order: Vec<usize> = pair.iter().flatten().copied().collect();
    let used: HashSet<usize> = from.iter().flatten().copied().collect();
    Ok(Changed {
        cells,
        added: (0..news.len()).filter(|i| pair[*i].is_none()).collect(),
        removed: (0..olds.len())
            .filter(|j| !taken[*j])
            .map(|j| old.rows[j].clone())
            .collect(),
        moved: order.windows(2).any(|w| w[0] > w[1]),
        new_columns: (0..new.heads.len())
            .filter(|c| from[*c].is_none())
            .map(|c| new.heads[c].clone())
            .collect(),
        old_columns: (0..old.heads.len())
            .filter(|c| !used.contains(c))
            .map(|c| old.heads[c].clone())
            .collect(),
        heads: new.heads,
        rows: new.rows,
    })
}

/// The first words of a row, to tell which it is.
fn label(row: &[String]) -> String {
    let mut parts: Vec<String> = row
        .iter()
        .filter(|c| !c.is_empty())
        .take(3)
        .map(|c| c.chars().take(28).collect())
        .collect();
    if parts.len() == 3 && parts.iter().map(String::len).sum::<usize>() > 50 {
        parts.pop();
    }
    parts.join(", ")
}

pub fn run(a: &Args) -> Done {
    let file = table_word(a)?;
    let path = Path::new(file);
    let (old, new) = match a.words.get(1) {
        Some(other) if Path::new(other).is_file() => {
            let read = |p: &str| std::fs::read(p).map_err(|e| format!("Can’t open {p}: {e}"));
            (read(file)?, read(other)?)
        }
        revision => {
            let revision = revision.map_or("HEAD", String::as_str);
            let new = std::fs::read(path).map_err(|e| format!("Can’t open {file}: {e}"))?;
            (at_revision(path, revision)?, new)
        }
    };
    let d = compare(&old, &new)?;
    if a.has("json") {
        let row = |r: &[String], heads: &[String]| -> Json {
            heads
                .iter()
                .cloned()
                .zip(r.iter().map(|c| json!(c)))
                .collect::<serde_json::Map<_, _>>()
                .into()
        };
        print_json(&json!({
            "changed": d.cells.iter().map(|(r, c, was, is)| json!({
                "row": r + 2, "column": d.heads[*c], "from": was, "to": is,
            })).collect::<Vec<_>>(),
            "added": d.added.iter().map(|r| json!({"row": r + 2, "cells": row(&d.rows[*r], &d.heads)})).collect::<Vec<_>>(),
            "removed": d.removed,
            "columns_added": d.new_columns,
            "columns_removed": d.old_columns,
            "order_changed": d.moved,
        }));
        return Ok(0);
    }
    if d.is_empty() {
        text::note(if old == new {
            "No changes."
        } else {
            "The same data, written differently."
        });
        return Ok(0);
    }
    for c in &d.new_columns {
        text::out(&(text::green(&format!("+ column {c}")) + "\n"));
    }
    for c in &d.old_columns {
        text::out(&(text::red(&format!("- column {c}")) + "\n"));
    }
    let mut by: BTreeMap<usize, Vec<&(usize, usize, String, String)>> = BTreeMap::new();
    for c in &d.cells {
        by.entry(c.0).or_default().push(c);
    }
    for (r, cells) in &by {
        text::out(&format!("  row {} ({})\n", r + 2, label(&d.rows[*r])));
        for (_, c, was, is) in cells {
            let blank = |s: &str| {
                if s.is_empty() {
                    "empty".to_string()
                } else {
                    s.to_string()
                }
            };
            text::out(&format!(
                "      {}: {} → {}\n",
                d.heads.get(*c).map_or("", String::as_str),
                text::red(&blank(was)),
                text::green(&blank(is))
            ));
        }
    }
    for r in &d.added {
        text::out(&(text::green(&format!("+ row {}: {}", r + 2, d.rows[*r].join(", "))) + "\n"));
    }
    for r in &d.removed {
        text::out(&(text::red(&format!("- {}", r.join(", "))) + "\n"));
    }
    if d.moved {
        text::out("  The rows are in another order.\n");
    }
    text::note(&format!(
        "{} changed, {} added, {} removed.",
        count(d.cells.len(), "cell"),
        count(d.added.len(), "row"),
        count(d.removed.len(), "row")
    ));
    Ok(0)
}
