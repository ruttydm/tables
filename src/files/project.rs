//! Settings: how a person likes numbers and dates, and what a project's files need.
//!
//! `~/.config/tables/config.toml` is the person's. A project can keep a `.tables.toml` in its
//! folder or any above it, so everyone who opens its files gets the same currency and rates.
//! Without either, the system's language and region decide.

use std::cell::{LazyCell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::SystemTime;

use serde::Deserialize;
use toml_edit::{DocumentMut, value};

use super::folders::Kept;
use crate::engine::eval::LazyRates;
use crate::engine::fx::Rates;
use crate::engine::locale::{DATE_SAMPLES, Locale, NUMBER_SAMPLES};
use crate::engine::{Cur, World};

pub const PROJECT: &str = ".tables.toml";

/// When a file last changed and how long it was.
pub type Stamp = Option<(SystemTime, u64)>;

pub fn stamp(path: &Path) -> Stamp {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(untagged)]
enum Paths {
    #[default]
    None,
    One(String),
    Many(Vec<String>),
}

impl Paths {
    fn from(&self, dir: &Path) -> Vec<PathBuf> {
        let all = match self {
            Self::None => &[][..],
            Self::One(p) => std::slice::from_ref(p),
            Self::Many(p) => p,
        };
        all.iter().map(|p| dir.join(home(p))).collect()
    }
}

/// `~/x` as a full path.
pub fn home(p: &str) -> PathBuf {
    match (p.strip_prefix("~/"), std::env::home_dir()) {
        (Some(rest), Some(home)) => home.join(rest),
        _ => p.into(),
    }
}

/// The person's own settings.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct User {
    /// `1.234,56`
    numbers: Option<String>,
    /// `2026-12-21`
    dates: Option<String>,
    /// 12 or 24.
    clock: Option<u8>,
    currency: Option<String>,
    rates: Paths,
    /// Groups in the list, of files that belong to no project.
    folder: Vec<Kept>,
}

/// A project's settings, shared by whoever works on it.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Shared {
    /// What totals are shown in.
    currency: Option<String>,
    /// Files with exchange rates, relative to this one.
    rates: Paths,
    /// Groups in the list.
    folder: Vec<Kept>,
}

/// The settings that apply to a file, or to the app's own tables.
#[derive(Clone, Debug)]
pub struct Settings {
    pub locale: Locale,
    /// What totals are shown in. The locale's currency unless something says otherwise.
    pub currency: Cur,
    /// Rate files, the most trusted first.
    pub rates: Vec<PathBuf>,
    pub project: Option<PathBuf>,
}

pub fn config_file() -> Option<PathBuf> {
    let dir = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| Some(std::env::home_dir()?.join(".config")))?;
    Some(dir.join("tables/config.toml"))
}

fn data_dir() -> Option<PathBuf> {
    let dir = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| Some(std::env::home_dir()?.join(".local/share")))?;
    Some(dir.join("tables"))
}

/// The central bank's rates, once downloaded.
pub fn downloaded() -> Option<PathBuf> {
    Some(data_dir()?.join("ecb-rates.csv"))
}

fn parse<T: Default + serde::de::DeserializeOwned>(path: &Path) -> Result<T, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => toml_edit::de::from_str(&text).map_err(|e| format!("{}: {e}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(T::default()),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

/// The system's language and region, as a locale name.
fn system() -> Option<Locale> {
    let var = |name: &str| std::env::var(name).ok().filter(|v| !v.is_empty());
    let named = ["LC_ALL", "LC_NUMERIC", "LANG"]
        .iter()
        .find_map(|v| Locale::from_name(&var(v)?));
    #[cfg(target_os = "macos")]
    let named = named.or_else(|| {
        // Apps started from the Dock have no `LANG`.
        let out = std::process::Command::new("defaults")
            .args(["read", "-g", "AppleLocale"])
            .output()
            .ok()?;
        Locale::from_name(String::from_utf8(out.stdout).ok()?.trim())
    });
    named.map(|mut l| {
        // People often keep an English system with their own country's money.
        if let Some(m) = var("LC_MONETARY").and_then(|m| Locale::from_name(&m)) {
            l.currency = m.currency;
        }
        l
    })
}

/// The project file for a folder: its own, or the nearest above it.
pub fn project_file(dir: &Path) -> Option<PathBuf> {
    let dir = std::path::absolute(dir).ok()?;
    dir.ancestors()
        .map(|d| d.join(PROJECT))
        .find(|f| f.is_file())
}

/// The groups in the list that a settings file names.
pub fn folders_in(file: &Path) -> Result<Vec<Kept>, String> {
    if config_file().is_some_and(|c| c == file) {
        Ok(parse::<User>(file)?.folder)
    } else {
        Ok(parse::<Shared>(file)?.folder)
    }
}

impl Settings {
    /// American style and no rates, until something is loaded.
    pub fn plain() -> Self {
        Self {
            locale: Locale::US,
            currency: Cur::USD,
            rates: Vec::new(),
            project: None,
        }
    }

    /// For files in `dir`, or for the app's own tables. A setting that makes no sense is an
    /// error, so a mistyped one isn't silently ignored.
    pub fn load(dir: Option<&Path>) -> Result<Self, String> {
        let mut locale = system().unwrap_or(Locale::US);
        let config = config_file();
        let user: User = match &config {
            Some(f) => parse(f)?,
            None => User::default(),
        };
        let wrong = |what: &str, given: &str, like: String| {
            let file = config.as_deref().unwrap_or(Path::new("")).display();
            format!("{file}: {what} = {given:?} isn’t one of: {like}")
        };
        if let Some(n) = &user.numbers
            && !locale.numbers_like(n)
        {
            return Err(wrong("numbers", n, NUMBER_SAMPLES.join("  ")));
        }
        if let Some(d) = &user.dates
            && !locale.dates_like(d)
        {
            let samples: Vec<&str> = DATE_SAMPLES.iter().map(|(s, _)| *s).collect();
            return Err(wrong("dates", d, samples.join(", ")));
        }
        match user.clock {
            None => {}
            Some(12) => locale.clock24 = false,
            Some(24) => locale.clock24 = true,
            Some(n) => return Err(wrong("clock", &n.to_string(), "12, 24".into())),
        }
        let currency = |file: &Path, given: &Option<String>| match given {
            None => Ok(None),
            Some(c) => Cur::named(c)
                .or_else(|| Cur::new(c))
                .map(Some)
                .ok_or_else(|| format!("{}: {c:?} isn’t a currency code.", file.display())),
        };
        let file = config.as_deref().unwrap_or(Path::new(""));
        if let Some(c) = currency(file, &user.currency)? {
            locale.currency = c;
        }
        let mut out = Self {
            locale,
            currency: locale.currency,
            rates: Vec::new(),
            project: dir.and_then(project_file),
        };
        if let Some(file) = &out.project {
            let shared: Shared = parse(file)?;
            if let Some(c) = currency(file, &shared.currency)? {
                out.currency = c;
            }
            out.rates = shared.rates.from(file.parent().unwrap_or(Path::new("/")));
        }
        if let Some(f) = &config {
            out.rates
                .extend(user.rates.from(f.parent().unwrap_or(Path::new("/"))));
        }
        out.rates.extend(downloaded().filter(|f| f.is_file()));
        Ok(out)
    }

    /// The rates these settings point to, read when a formula first needs one.
    pub fn rates(&self) -> LazyRates {
        let files = self.rates.clone();
        Rc::new(LazyCell::new(Box::new(move || load_rates(&files).0)))
    }

    /// Everything formulas in a file can reach.
    pub fn world(&self, path: Option<PathBuf>) -> World {
        World {
            rates: self.rates(),
            books: Some(super::library::shared()),
            path,
        }
    }
}

type Read = (Vec<Stamp>, Rates, Vec<String>);

/// The rates in some files together, and what was wrong with any that couldn't be read. An
/// earlier file's rate for a day wins.
pub fn load_rates(files: &[PathBuf]) -> (Rates, Vec<String>) {
    thread_local! {
        static SEEN: RefCell<HashMap<Vec<PathBuf>, Read>> = RefCell::default();
    }
    let stamps: Vec<Stamp> = files.iter().map(|f| stamp(f)).collect();
    if let Some((_, rates, wrong)) = SEEN.with_borrow(|s| {
        s.get(files)
            .filter(|(seen, ..)| *seen == stamps)
            .map(|(a, b, c)| (a.clone(), b.clone(), c.clone()))
    }) {
        return (rates, wrong);
    }
    let mut rates = Rates::default();
    let mut wrong = Vec::new();
    for f in files {
        let read = std::fs::read_to_string(f)
            .map_err(|e| e.to_string())
            .and_then(|t| Rates::from_csv(&t));
        match read {
            Ok(r) => rates.fill_from(&r),
            Err(e) => wrong.push(format!("{}: {e}", f.display())),
        }
    }
    SEEN.with_borrow_mut(|s| {
        s.insert(files.to_vec(), (stamps, rates.clone(), wrong.clone()));
    });
    (rates, wrong)
}

/// Changes one of the person's settings, leaving the rest of the file as it is. `None` goes back
/// to what the system says.
pub fn set_user(key: &str, to: Option<&str>) -> Result<(), String> {
    let file = config_file().ok_or("There is no home folder to keep settings in.")?;
    let text = std::fs::read_to_string(&file).unwrap_or_default();
    let mut doc: DocumentMut = text
        .parse()
        .map_err(|e| format!("{}: {e}", file.display()))?;
    match (key, to) {
        (_, None) => {
            doc.remove(key);
        }
        ("clock", Some(v)) => doc[key] = value(v.parse::<i64>().map_err(|e| e.to_string())?),
        (_, Some(v)) => doc[key] = value(v),
    }
    super::replace(&file, doc.to_string().as_bytes())
        .map_err(|e| format!("{}: {e}", file.display()))
}
