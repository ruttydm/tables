//! `tables render`: a picture of a table, drawn as the app draws it, for looking at rather than
//! reading.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use rune::prefs::Prefs;

use super::args::Args;
use super::source::{From, Source};
use super::text::{self, count};
use super::{Done, diff, look, table_word};
use crate::app::App;
use crate::engine::Pos;
use crate::grid;
use crate::grid::Layout;
use crate::palette::Palette;
use crate::store::{Doc, FileDoc};

/// The widest and tallest a picture gets, which is as much as graphics cards take.
const MOST: f32 = 16_000.0;
/// Models that look at pictures shrink wider ones, and small text goes first.
const READABLE: f32 = 2_400.0;

/// Set for the process that draws.
pub const DRAWS: &str = "TABLES_DRAWS";

thread_local! {
    /// The window a picture is taken of. Rune asks for it once it has set up.
    static READY: RefCell<Option<App>> = const { RefCell::new(None) };
}

pub enum Look {
    Plain { dark: bool },
    Themed(Palette),
}

/// `light`, `dark`, `desktop`, or an Omarchy theme by name or folder.
fn look(name: Option<&str>) -> Result<Look, String> {
    match name {
        Some("light") => return Ok(Look::Plain { dark: false }),
        Some("dark") => return Ok(Look::Plain { dark: true }),
        _ => {}
    }
    #[cfg(target_os = "linux")]
    {
        use crate::omarchy;
        let Some(name) = name.filter(|n| *n != "desktop") else {
            return Ok(omarchy::palette().map_or(Look::Plain { dark: false }, Look::Themed));
        };
        let home = std::env::home_dir().unwrap_or_default();
        let places = [
            PathBuf::from(name),
            home.join(".config/omarchy/themes").join(name),
            home.join(".local/share/omarchy/themes").join(name),
        ];
        let file = places
            .iter()
            .flat_map(|p| [p.join("colors.toml"), p.clone()])
            .find(|p| p.is_file())
            .ok_or_else(|| {
                format!("There is no theme {name:?}. Use light, dark, desktop, or a folder with a colors.toml.")
            })?;
        let read = std::fs::read_to_string(&file).ok();
        read.and_then(|t| omarchy::parse(&t))
            .map(|p| Look::Themed(Palette { rounding: 0.0, ..p }))
            .ok_or_else(|| format!("{} has no colours to use.", file.display()))
    }
    #[cfg(not(target_os = "linux"))]
    match name {
        None | Some("desktop") => Ok(Look::Plain { dark: false }),
        Some(name) => Err(format!("There is no theme {name:?}. Use light or dark.")),
    }
}

/// The cells that differ from a revision, and a line that says how.
fn changes(s: &Source, revision: &str) -> Result<(BTreeSet<Pos>, String), String> {
    let From::File(table) = &s.from else {
        return Err("Only files have earlier versions to compare with.".into());
    };
    let new = std::fs::read(&table.path).map_err(|e| e.to_string())?;
    let d = diff::compare(&diff::at_revision(&table.path, revision)?, &new)?;
    let cols = s.sheet.data().0;
    let added = d
        .added
        .iter()
        .flat_map(|r| (0..cols).map(|c| Pos::new(c, *r as u32 + 1)));
    let cells = d
        .cells
        .iter()
        .map(|(r, c, ..)| Pos::new(*c as u32, *r as u32 + 1));
    let said = format!(
        "Since {revision}: {} changed, {} added, {} removed.",
        count(d.cells.len(), "cell"),
        count(d.added.len(), "row"),
        count(d.removed.len(), "row"),
    );
    Ok((cells.chain(added).collect(), said))
}

/// Drawing reports its timings on standard error, which is of no use to whoever asked. So it's
/// done in a process of its own, and what that says is passed on without them.
pub fn run(a: &Args) -> Done {
    if std::env::var_os(DRAWS).is_some() {
        return draw(a);
    }
    again("1")
}

/// Runs this same command once more, told which part it is to draw.
pub fn again(part: &str) -> Done {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let out = std::process::Command::new(exe)
        .args(std::env::args_os().skip(1))
        .env(DRAWS, part)
        .stdout(std::process::Stdio::inherit())
        .output()
        .map_err(|e| format!("Couldn’t draw the table: {e}"))?;
    for line in String::from_utf8_lossy(&out.stderr).lines() {
        if !line.starts_with("rune: ") {
            eprintln!("{line}");
        }
    }
    Ok(out.status.code().map_or(2, |c| c as u8))
}

/// The columns and rows a picture has unless it's told otherwise: those in view in the app, and
/// what is under the data.
pub fn shown(s: &Source, a: &Args) -> Result<(Vec<u32>, Vec<u32>), String> {
    let whole = a.has("all");
    let mut cols = look::chosen(s, a)?;
    if !whole && !a.has("cols") {
        cols.retain(|c| !s.sheet.is_hidden(*c));
    }
    let filtered = s.calc.hidden().clone();
    let end = s.data_rows().end;
    let mut rows = s.filtered(a)?;
    if !whole {
        rows.retain(|r| !filtered.contains(*r));
    }
    if !a.has("where") {
        rows.extend(end..s.calc.extent(&s.sheet).1);
    }
    Ok((cols, rows))
}

fn draw(a: &Args) -> Done {
    let s = Source::open(table_word(a)?)?;
    let (mut cols, mut rows) = shown(&s, a)?;
    if let Some(word) = a.words.get(1) {
        let r = look::range(word)
            .ok_or_else(|| format!("{word:?} isn’t a range. Write one like B2:D9."))?;
        cols.retain(|c| (r.min.col..=r.max.col).contains(c));
        rows.retain(|row| (r.min.row..=r.max.row).contains(row));
    }
    let since = a.get("since").or(a.has("changes").then_some("HEAD"));
    let (marked, said) = match since {
        Some(revision) => changes(&s, revision)?,
        None => Default::default(),
    };
    let limit = match a.number("limit")? {
        Some(0) => usize::MAX,
        Some(n) => n,
        None => 50,
    };
    let all = rows.len();
    if since.is_some() && all > limit {
        // What changed comes first, wherever it is.
        let on: BTreeSet<u32> = marked.iter().map(|p| p.row).collect();
        let (mut first, rest): (Vec<u32>, Vec<u32>) = rows.iter().partition(|r| on.contains(r));
        first.extend(rest);
        rows = first;
    }
    rows.truncate(limit);
    rows.sort_unstable();
    if cols.is_empty() {
        return Err("There are no columns to draw.".into());
    }

    let look = look(a.get("theme"))?;
    let asked: f32 = match a.get("scale") {
        Some(s) => s
            .parse()
            .ok()
            .filter(|s| (0.5..=4.0).contains(s))
            .ok_or("--scale goes from 0.5 to 4.")?,
        None => 2.0,
    };
    let out = match a.get("out") {
        Some(p) => PathBuf::from(p),
        None => {
            let dir = std::env::temp_dir().join("tables");
            let stem = Path::new(&s_title(&s.from)).with_extension("png");
            dir.join(stem)
        }
    };
    let (columns, drawn_rows) = (cols.len(), rows.len());
    let drawn = paint(s, &cols, &rows, marked, look, asked, &out)?;
    let ([w, h], scale) = (drawn.size, drawn.scale);

    text::out(&format!("{}\n", out.display()));
    if !said.is_empty() {
        text::note(&said);
    }
    let mut of = format!("{drawn_rows} of {}", count(all, "row"));
    if drawn_rows == all {
        of = count(all, "row");
    }
    text::note(&format!(
        "{of}, {}, {} × {} pixels.",
        count(columns, "column"),
        (w.ceil() * scale) as u32,
        (h.ceil() * scale) as u32,
    ));
    if w > READABLE {
        text::note(
            "It is wide enough that small text may be lost on whoever looks at it. Pick columns with --cols.",
        );
    }
    Ok(0)
}

/// Draws some rows and columns of a table to a file, and says where everything in it is. A
/// process can do this once.
pub fn paint(
    mut s: Source,
    cols: &[u32],
    rows: &[u32],
    marked: BTreeSet<Pos>,
    look: Look,
    scale: f32,
    out: &Path,
) -> Result<Layout, String> {
    let themed = matches!(look, Look::Themed(_));
    let mut spec = crate::spec(|| READY.take().expect("made before the window"));
    spec.min_size = None;
    #[cfg(target_os = "linux")]
    if themed && let Some(font) = crate::omarchy::font() {
        let font: &'static str = font.leak();
        spec.families = (font, font);
        crate::theme::use_mono();
    }

    // Everything else is hidden, so the picture is just what was asked for.
    s.sheet.freeze = 0;
    for c in 0..s.sheet.cols() {
        s.sheet.set_hidden(c, !cols.contains(&c));
    }
    let shown: BTreeSet<u32> = rows.iter().copied().collect();
    let first = u32::from(s.sheet.header);
    s.calc.hide(
        (first..s.sheet.rows())
            .filter(|r| !shown.contains(r))
            .collect(),
    );

    let path = match &s.from {
        From::File(t) => Some(t.path.clone()),
        From::App(..) => None,
    };
    let mut app = App::with(Prefs::memory());
    app.docs = vec![Doc::new("picture".into(), s.title(), 0, s.sheet)];
    app.show(0);
    app.calc = s.calc;
    // The app has just measured without the files that formulas read.
    crate::open::fit(&mut app.docs[0].sheet, &app.calc);
    grid::measure(&mut app);
    // Links are to files beside it.
    app.docs[0].file = path.map(|path| FileDoc { path, table: None });
    app.picture = true;
    app.marked = Rc::new(marked);
    match look {
        Look::Plain { dark } => app.dark = Some(dark),
        Look::Themed(p) => app.desktop = Some(p),
    }
    // What is above the cells is as high as the picture's width makes it.
    let [w, _] = grid::size(&app);
    app.viewport = [0.0, 0.0, w, 0.0];
    let [w, h] = grid::size(&app);
    app.viewport = [0.0, 0.0, w, h];
    app.band = grid::band(&app);
    let mut layout = grid::layout(&app);
    READY.set(Some(app));

    let scale = scale.min(MOST / w).min(MOST / h);
    if scale < 0.5 {
        return Err(format!(
            "That is {} by {}, too much for one picture. Use --limit, --cols or a range.",
            count(shown.len(), "row"),
            count(cols.len(), "column"),
        ));
    }
    if let Some(dir) = out.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    // One from before mustn't pass for this one.
    std::fs::remove_file(out).ok();
    let size = format!("{}x{}", w.ceil(), h.ceil());
    spec.size = (w.ceil(), h.ceil());
    crate::build_from(spec)
        .args(
            [
                "--snap",
                &out.to_string_lossy(),
                "--settle",
                "--size",
                &size,
                "--scale",
                &scale.to_string(),
            ]
            .map(String::from)
            .to_vec(),
        )
        .try_run()
        .map_err(|e| format!("Couldn’t draw the table: {e}"))?;
    if !out.is_file() {
        return Err("Couldn’t draw the table: no picture came out.".into());
    }
    layout.scale = scale;
    Ok(layout)
}

fn s_title(from: &From) -> String {
    match from {
        From::File(t) => t.title(),
        From::App(id, ..) => id.clone(),
    }
}
