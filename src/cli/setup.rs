//! Commands about the app rather than a table: `open`, `list`, `config`, `functions`, `skill`.

use std::path::{Path, PathBuf};

use serde_json::json;

use super::Done;
use super::args::Args;
use super::look::print_json;
use super::source::app_tables;
use super::text::{self, Column, count};
use crate::engine::functions::FUNCTIONS;
use crate::engine::{Format, Value, date, value};
use crate::files::project::{self, Settings};

const SKILL: &str = include_str!("SKILL.md");

pub fn open(a: &Args) -> Done {
    if a.words.is_empty() {
        return Err("Which file?".into());
    }
    let files = a
        .words
        .iter()
        .map(|f| {
            // Says what's wrong here rather than in a window.
            crate::files::Table::open(Path::new(f)).map(|(t, _)| t.path)
        })
        .collect::<Result<Vec<PathBuf>, _>>()?;
    #[cfg(unix)]
    if crate::mcp::hand_over(&files)? {
        return Ok(0);
    }
    start(&files)?;
    Ok(0)
}

/// Opens the app on some files, and leaves it running.
fn start(files: &[PathBuf]) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut app = std::process::Command::new(exe);
    app.args(files)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut app, 0);
    app.spawn()
        .map_err(|e| format!("Can’t open the app: {e}"))?;
    Ok(())
}

pub fn list(a: &Args) -> Done {
    super::source::settings(None)?;
    let docs = app_tables();
    if a.has("json") {
        print_json(&json!(
            docs.iter()
                .map(|d| {
                    let (cols, rows) = d.sheet.used();
                    json!({"id": d.id, "title": d.title, "columns": cols, "rows": rows})
                })
                .collect::<Vec<_>>()
        ));
        return Ok(0);
    }
    if docs.is_empty() {
        text::note("The app has no tables yet.");
        return Ok(0);
    }
    let columns = ["title", "size", "id"].map(|n| Column {
        name: n.into(),
        right: false,
    });
    let rows: Vec<Vec<String>> = docs
        .iter()
        .map(|d| {
            let (cols, rows) = d.sheet.used();
            let title = if d.title.is_empty() {
                "Untitled"
            } else {
                &d.title
            };
            vec![title.into(), format!("{cols} × {rows}"), d.id.clone()]
        })
        .collect();
    text::out(&text::grid(&columns, &rows, 48));
    Ok(0)
}

pub fn config(a: &Args) -> Done {
    const KEYS: [&str; 4] = ["numbers", "dates", "clock", "currency"];
    if let Some(key) = a.words.first() {
        if !KEYS.contains(&key.as_str()) {
            return Err(format!(
                "There is no setting {key:?}. There are: {}.",
                KEYS.join(", ")
            ));
        }
        let to = a.words.get(1).map(String::as_str);
        if to.is_none() && !a.has("unset") {
            return Err(format!("Set {key} to what? Or take it out with --unset."));
        }
        let file = project::config_file().ok_or("There is no home folder.")?;
        let before = std::fs::read(&file).ok();
        project::set_user(key, to.filter(|_| !a.has("unset")))?;
        // A value that makes no sense is put back rather than left to break the app.
        if let Err(e) = Settings::load(None) {
            match before {
                Some(b) => crate::files::replace(&file, &b).ok(),
                None => std::fs::remove_file(&file).ok(),
            };
            return Err(e);
        }
    }
    let s = super::source::settings(Some(Path::new("./x")))?;
    let l = s.locale;
    let show = |v: Value, f| value::display(&v, f, None);
    text::out(&format!(
        "numbers   {}\ndates     {}\nclock     {}\ncurrency  {}, shown as {}\n",
        l.number_sample(),
        l.date_sample(),
        if l.clock24 { "24" } else { "12" },
        l.currency,
        show(Value::Money(-1234.5, l.currency), Format::Currency),
    ));
    if let Some(p) = &s.project {
        text::out(&format!(
            "\nHere, totals are in {} because of {}\n",
            s.currency,
            p.display()
        ));
    }
    let now = show(
        Value::Num(date::serial(2026, 12, 21) + 0.6),
        Format::DateTime,
    );
    text::out(&format!("\nA time looks like {now}.\n"));
    if let Some(f) = project::config_file() {
        let made = if f.is_file() {
            ""
        } else {
            " (not there yet: these are the system’s)"
        };
        text::note(&format!("Settings are in {}{made}", f.display()));
    }
    for r in &s.rates {
        text::note(&format!("Exchange rates from {}", r.display()));
    }
    Ok(0)
}

pub fn functions(a: &Args) -> Done {
    let word = a
        .words
        .first()
        .map(|w| w.to_lowercase())
        .unwrap_or_default();
    let found: Vec<_> = FUNCTIONS
        .iter()
        .filter(|f| f.name.to_lowercase().contains(&word) || f.help.to_lowercase().contains(&word))
        .collect();
    if a.has("json") {
        print_json(&json!(
            found
                .iter()
                .map(|f| json!({"name": f.name, "takes": f.args, "about": f.help}))
                .collect::<Vec<_>>()
        ));
        return Ok(0);
    }
    for f in &found {
        text::out(&format!(
            "{}({})\n    {}\n",
            text::bold(f.name),
            f.args,
            f.help
        ));
    }
    text::note(&count(found.len(), "function"));
    Ok(0)
}

pub fn skill(a: &Args) -> Done {
    if !a.has("install") {
        text::out(SKILL);
        return Ok(0);
    }
    let home = std::env::home_dir().ok_or("There is no home folder.")?;
    let mut n = 0;
    for agent in [".claude", ".codex"] {
        let dir = home.join(agent);
        if !dir.is_dir() {
            continue;
        }
        let to = dir.join("skills/tables/SKILL.md");
        crate::files::replace(&to, SKILL.as_bytes())
            .map_err(|e| format!("Can’t write {}: {e}", to.display()))?;
        text::note(&format!("Installed {}", to.display()));
        n += 1;
    }
    if n == 0 {
        return Err(
            "Neither Claude Code nor Codex is set up here: there is no ~/.claude or ~/.codex."
                .into(),
        );
    }
    Ok(0)
}
