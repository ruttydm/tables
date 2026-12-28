//! The grid: where cells are, what the pointer does to them, and how they draw.
//!
//! Only what's in view is built, and an empty cell builds nothing: the ruling is one set of lines
//! and the selection one box, however large the sheet.

use rune::{
    Align, Color, Cursor, Drag, El, Key, Phase, PointerPress, Shape, Spring, Tx, canvas, col, el,
    icon, row, text, text_input,
};
use rune_kit::{Kit, ScrollBar};

use crate::actions;
use crate::app::{App, Hold};
use crate::edit::Place;
use crate::engine::look::{Line, Show};
use crate::engine::schema::Money;
use crate::engine::{
    Format, HAlign, Pos, Rect, Sheet, Tint, Value, col_name, locale, parse, value,
};
use crate::links::Lead;
use crate::theme::{Theme, cell_font, font, icons, sized_width};
use crate::top;

pub const ROW_H: f32 = 26.0;
/// The strip of column letters.
pub const HEAD_H: f32 = 24.0;
/// The strip of row numbers.
pub const GUTTER: f32 = 44.0;
const PAD: f32 = 7.0;
pub const SCROLLER: &str = "grid-scroll";
/// Rows and columns drawn past each edge, so a small scroll rebuilds nothing.
const SPARE: u32 = 6;

/// A half-open range of rows and columns.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Band {
    pub cols: (u32, u32),
    pub rows: (u32, u32),
}

fn col_x(sheet: &Sheet, col: u32) -> f32 {
    (0..col).map(|c| sheet.width(c)).sum()
}

fn col_at(sheet: &Sheet, x: f32) -> u32 {
    let mut edge = 0.0;
    for c in 0..sheet.cols() {
        edge += sheet.width(c);
        if x < edge {
            return c;
        }
    }
    sheet.cols() - 1
}

/// The first row that scrolls. A header row is drawn with the column letters instead.
fn first_row(sheet: &Sheet) -> u32 {
    u32::from(sheet.header)
}

fn strip_height(app: &App) -> f32 {
    HEAD_H
        + if app.sheet().header {
            row_height(app, 0)
        } else {
            0.0
        }
}

/// The height of a line of text that goes on under another.
const LINE_H: f32 = 17.0;

/// The rows that are higher than usual, for their large text or because text goes on under itself.
#[derive(Clone, Debug, Default)]
pub struct Tall {
    rows: Vec<TallRow>,
}

#[derive(Clone, Copy, Debug)]
struct TallRow {
    row: u32,
    more: f32,
    /// What the rows in view above it add up to, without a header row.
    above: f32,
    wraps: bool,
}

impl Tall {
    fn at(&self, row: u32) -> Option<&TallRow> {
        let i = self.rows.binary_search_by_key(&row, |r| r.row).ok()?;
        Some(&self.rows[i])
    }

    /// How much the rows above one add.
    fn above(&self, row: u32) -> f32 {
        let i = self.rows.partition_point(|r| r.row < row);
        i.checked_sub(1).map_or(0.0, |i| {
            let last = &self.rows[i];
            last.above + last.more
        })
    }
}

/// Text as lines that fit in a width, broken between words where there are any.
pub fn lines(s: &str, room: f32, bold: bool, size: f32) -> Vec<String> {
    let wide = |s: &str| sized_width(s, bold, size);
    let mut out = Vec::new();
    for part in s.lines() {
        let mut line = String::new();
        for word in part.split(' ') {
            let next = if line.is_empty() {
                word.to_string()
            } else {
                format!("{line} {word}")
            };
            if wide(&next) <= room {
                line = next;
                continue;
            }
            if !line.is_empty() {
                out.push(std::mem::take(&mut line));
            }
            for c in word.chars() {
                line.push(c);
                if wide(&line) > room && line.chars().count() > 1 {
                    line.pop();
                    out.push(std::mem::replace(&mut line, c.to_string()));
                }
            }
        }
        out.push(line);
    }
    if out.is_empty() {
        out.push(String::new());
    }
    out
}

/// The lines a cell's text takes, when its column lets it take several.
fn wrapped(app: &App, p: Pos) -> Option<Vec<String>> {
    let sheet = app.sheet();
    if !sheet.look.wraps(p.col) || p.row < u32::from(sheet.header) || sheet.is_hidden(p.col) {
        return None;
    }
    let Value::Text(s) = app.calc.value(p) else {
        return None;
    };
    let style = sheet.style(p);
    let bold = style.bold || app.calc.top.wear(p).bold;
    let size = style.size.map_or(13.0, f32::from);
    Some(lines(&s, sheet.width(p.col) - 2.0 * PAD, bold, size))
}

/// Measures the rows again, after a change to what cells hold or how wide columns are.
pub fn measure(app: &mut App) {
    let sheet = app.sheet();
    let mut found: std::collections::BTreeMap<u32, (f32, bool)> = (app.calc.top.tall.iter())
        .map(|(row, h)| (*row, (*h, false)))
        .collect();
    let end = app.calc.extent(sheet).1;
    for col in (sheet.look.columns.iter())
        .filter(|(_, k)| k.wrap)
        .map(|(c, _)| *c)
    {
        for row in first_row(sheet)..end {
            let p = Pos::new(col, row);
            if sheet.cell(p).is_none() {
                continue;
            }
            let count = wrapped(app, p).map_or(1, |l| l.len());
            if count > 1 {
                let e = found.entry(row).or_default();
                *e = (e.0.max((count - 1) as f32 * LINE_H), true);
            }
        }
    }
    let (first, mut above) = (first_row(sheet), 0.0);
    let rows = (found.into_iter())
        .filter(|(row, _)| !app.calc.hidden().contains(*row))
        .map(|(row, (more, wraps))| {
            let at = TallRow {
                row,
                more,
                above,
                wraps,
            };
            if row >= first {
                above += more;
            }
            at
        })
        .collect();
    app.tall = std::rc::Rc::new(Tall { rows });
}

/// How high a row is: more than usual with large text in it.
fn row_height(app: &App, row: u32) -> f32 {
    ROW_H + app.tall.at(row).map_or(0.0, |r| r.more)
}

/// How high a cell's own line is: in a row that grew for a long text, what is beside that text
/// stays level with its first line.
fn line_height(app: &App, row: u32) -> f32 {
    match app.tall.at(row) {
        Some(r) if r.wraps => ROW_H,
        Some(r) => ROW_H + r.more,
        None => ROW_H,
    }
}

/// Where a row starts in the scrolling part.
fn row_y(app: &App, row: u32) -> f32 {
    place(app, row) as f32 * ROW_H + app.tall.above(row)
}

/// How much of what is above the table is in view, and how far the rows have scrolled.
fn lift(app: &App) -> (f32, f32) {
    let above = top::height(app);
    let sy = app.scroll.get()[1];
    ((above - sy).max(0.0), (sy - above).max(0.0))
}

/// Where the middle of a row is in the window.
#[cfg(test)]
pub fn row_middle(app: &App, row: u32) -> f32 {
    let y = if row < first_row(app.sheet()) {
        HEAD_H
    } else {
        strip_height(app) + row_y(app, row)
    };
    app.viewport[1] + top::height(app) - app.scroll.get()[1] + y + row_height(app, row) / 2.0
}

/// How many rows are in view above a row, not counting a header.
fn place(app: &App, row: u32) -> u32 {
    app.calc
        .hidden()
        .place(row)
        .saturating_sub(first_row(app.sheet()))
}

/// The row at a height in the scrolling part.
fn row_at(app: &App, y: f32) -> u32 {
    let sheet = app.sheet();
    let first = first_row(sheet);
    let tall = &app.tall.rows;
    let start = |r: &TallRow| place(app, r.row) as f32 * ROW_H + r.above;
    let i = tall.partition_point(|r| r.row < first || start(r) <= y);
    let mut past = 0.0;
    if let Some(r) = i
        .checked_sub(1)
        .map(|i| &tall[i])
        .filter(|r| r.row >= first)
    {
        if y < start(r) + ROW_H + r.more {
            return r.row;
        }
        past = r.above + r.more;
    }
    let place = ((y - past) / ROW_H).floor().max(0.0) as u32 + first;
    app.calc.hidden().row(place).min(sheet.rows() - 1)
}

/// The row some rows in view further down, or up.
fn row_off(app: &App, row: u32, by: i64) -> u32 {
    let first = first_row(app.sheet());
    let place = (i64::from(place(app, row)) + by).max(0) as u32 + first;
    app.calc.hidden().row(place).min(app.sheet().rows() - 1)
}

/// How tall the scrolling part is.
fn body_height(app: &App) -> f32 {
    row_y(app, app.sheet().rows())
}

/// The columns that stay in view and how wide they are together. None while they would leave too
/// little room for the rest.
fn frozen(app: &App) -> (u32, f32) {
    let sheet = app.sheet();
    let w = col_x(sheet, sheet.freeze);
    if w + 160.0 > app.viewport[2] - GUTTER {
        (0, 0.0)
    } else {
        (sheet.freeze, w)
    }
}

/// How large a table draws, without anything past what it holds.
pub fn size(app: &App) -> [f32; 2] {
    let sheet = app.sheet();
    let least = if sheet.look.has_top() {
        top::LEAST
    } else {
        0.0
    };
    [
        (GUTTER + col_x(sheet, sheet.cols())).max(least),
        top::height(app) + strip_height(app) + body_height(app),
    ]
}

/// Text in a picture: where its first letter stands, on its line.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Word {
    pub text: String,
    pub x: f32,
    pub y: f32,
    pub size: f32,
}

/// Where the parts of a picture are, for cutting it into pages.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Layout {
    pub scale: f32,
    pub size: [f32; 2],
    /// How high the title, cards and charts are, and then the headings with the letters.
    pub above: f32,
    pub strip: f32,
    /// Where each row starts and ends.
    pub rows: Vec<[f32; 2]>,
    pub words: Vec<Word>,
}

#[cfg(not(target_arch = "wasm32"))]
pub fn layout(app: &App) -> Layout {
    let sheet = app.sheet();
    let (above, strip) = (top::height(app), strip_height(app));
    let mut out = Layout {
        scale: 1.0,
        size: size(app),
        above,
        strip,
        rows: Vec::new(),
        words: top::words(app),
    };
    let first = first_row(sheet);
    let shown = (0..sheet.rows()).filter(|r| *r < first || !app.calc.hidden().contains(*r));
    for row in shown {
        let y = if row < first {
            above + HEAD_H
        } else {
            above + strip + row_y(app, row)
        };
        if row >= first {
            out.rows.push([y, y + row_height(app, row)]);
        }
        for col in (0..sheet.cols()).filter(|c| !sheet.is_hidden(*c)) {
            let p = Pos::new(col, row);
            let Some(found) = app.calc.values().get(&p) else {
                continue;
            };
            let style = sheet.style(p);
            let size = style.size.map_or(13.0, f32::from);
            let look = sheet.look.columns.get(&col);
            let shown = match (look.and_then(|k| k.title.clone()), app.is_link(p)) {
                (Some(title), _) if sheet.header && row == 0 => title,
                (_, true) => app.lead(p).map_or_else(String::new, |l| l.name),
                _ => app.calc.display(sheet, p),
            };
            let right = match style.align {
                Some(a) => a == HAlign::Right,
                None if sheet.header && row == 0 => is_numeric(app, col),
                None => matches!(found.value, Value::Num(_) | Value::Money(..)),
            };
            let several = wrapped(app, p).filter(|l| l.len() > 1);
            for (i, text) in several
                .unwrap_or_else(|| vec![shown])
                .into_iter()
                .enumerate()
            {
                let left = GUTTER + col_x(sheet, col);
                let long = sized_width(&text, style.bold, size);
                let x = if right {
                    left + (sheet.width(col) - PAD - long).max(PAD)
                } else {
                    left + PAD
                };
                let y = y + line_height(app, row) / 2.0 + size * 0.36 + i as f32 * LINE_H;
                out.words.push(Word { text, x, y, size });
            }
        }
    }
    out
}

/// The rows and columns that fall in the viewport.
fn visible(app: &App) -> Band {
    let sheet = app.sheet();
    let sx = app.scroll.get()[0];
    let (above, sy) = lift(app);
    let [_, _, w, h] = app.viewport;
    let still = frozen(app).1;
    Band {
        cols: (
            col_at(sheet, sx + still),
            col_at(sheet, sx + (w - GUTTER).max(0.0)) + 1,
        ),
        rows: (
            row_at(app, sy),
            row_at(app, sy + (h - above - strip_height(app)).max(0.0)) + 1,
        ),
    }
}

pub fn band(app: &App) -> Band {
    let v = visible(app);
    let sheet = app.sheet();
    Band {
        cols: (
            v.cols.0.saturating_sub(SPARE / 2),
            (v.cols.1 + SPARE / 2).min(sheet.cols()),
        ),
        rows: (
            row_off(app, v.rows.0, -i64::from(SPARE * 2)),
            (row_off(app, v.rows.1, i64::from(SPARE * 2)) + 1).min(sheet.rows()),
        ),
    }
}

fn band_covers(app: &App) -> bool {
    let (v, b) = (visible(app), app.band);
    b.cols.0 <= v.cols.0 && v.cols.1 <= b.cols.1 && b.rows.0 <= v.rows.0 && v.rows.1 <= b.rows.1
}

pub fn arrow(key: &Key) -> Option<(i32, i32)> {
    match key {
        Key::Left => Some((-1, 0)),
        Key::Right => Some((1, 0)),
        Key::Up => Some((0, -1)),
        Key::Down => Some((0, 1)),
        _ => None,
    }
}

/// The cell some steps away, passing over rows and columns that are hidden.
pub fn step(app: &App, p: Pos, (dc, dr): (i32, i32)) -> Pos {
    let sheet = app.sheet();
    let to = |at: u32, d: i32, n: u32, skip: &dyn Fn(u32) -> bool| {
        let (way, mut left) = (i64::from(d.signum()), d.unsigned_abs());
        let (mut at, mut next) = (at, i64::from(at));
        while left > 0 {
            next += way;
            if !(0..i64::from(n)).contains(&next) {
                break;
            }
            if !skip(next as u32) {
                at = next as u32;
                left -= 1;
            }
        }
        at
    };
    Pos::new(
        to(p.col, dc, sheet.cols(), &|c| sheet.is_hidden(c)),
        to(p.row, dr, sheet.rows(), &|r| app.calc.hidden().contains(r)),
    )
}

/// Scrolls just far enough to show a cell.
pub fn reveal(app: &mut App, p: Pos, tx: &mut Tx) {
    let sheet = app.sheet();
    let [sx, sy] = app.scroll.get();
    let [_, _, w, h] = app.viewport;
    let nudge = |at: f32, lo: f32, hi: f32, room: f32| {
        if lo < at || hi - lo > room {
            lo
        } else if hi > at + room {
            hi - room
        } else {
            at
        }
    };
    // Room past the cell for the fill handle, which hangs 6pt over its corner. The last row and
    // column have no handle, and nothing to scroll past.
    let hang = |at: u32, n: u32| if at + 1 < n { 6.0 } else { 0.0 };
    let (still, still_w) = frozen(app);
    let x0 = col_x(sheet, p.col) - still_w;
    let x = if p.col < still {
        sx
    } else {
        nudge(
            sx,
            x0,
            x0 + sheet.width(p.col) + hang(p.col, sheet.cols()),
            w - GUTTER - still_w,
        )
    };
    let y = if p.row < first_row(sheet) {
        sy
    } else {
        let (above, now) = lift(app);
        let y0 = row_y(app, p.row);
        let room = h - above - strip_height(app);
        // The part above scrolls away first, so a step down moves everything by as much.
        let y1 = y0 + row_height(app, p.row) + hang(p.row, sheet.rows());
        sy + nudge(now, y0, y1, room) - now
    };
    if [x, y] != [sx, sy] {
        app.scroll.set([x, y]);
        tx.scroll_to_instant(SCROLLER, x, y);
    }
    app.band = band(app);
}

/// Where in the grid a press began, which decides what dragging does.
#[derive(Clone, Copy, PartialEq)]
enum Zone {
    Body,
    /// The column letters, and the header row under them.
    Strip,
    Gutter,
    Corner,
}

/// The cell under a point in the window.
fn cell_at(app: &App, x: f32, y: f32, from: Zone) -> Pos {
    let sheet = app.sheet();
    let [vx, vy, ..] = app.viewport;
    let sx = app.scroll.get()[0];
    let (above, sy) = lift(app);
    let vy = vy + above;
    let top = strip_height(app);
    let row = if sheet.header && y - vy < top && (from == Zone::Strip || sy == 0.0) {
        0
    } else {
        row_at(app, y - vy - top + sy)
    };
    let x = x - vx - GUTTER;
    let still = (0.0..frozen(app).1).contains(&x);
    Pos::new(col_at(sheet, if still { x } else { x + sx }), row)
}

fn pointer(app: &mut App, d: &mut Drag, tx: &mut Tx, zone: Zone) {
    let [x, y] = d.window;
    let p = cell_at(app, x, y, zone);
    let (last_col, last_row) = (app.sheet().cols() - 1, app.sheet().rows() - 1);
    match d.phase {
        Phase::Down => {
            app.swipe.close();
            let letters = zone == Zone::Strip && y - app.viewport[1] - lift(app).0 < HEAD_H;
            if app.can_point() {
                app.hold = Some(Hold::Point(p));
                let (a, b) = match zone {
                    Zone::Gutter => (Pos::new(0, p.row), Pos::new(last_col, p.row)),
                    _ => (p, p),
                };
                app.point_at(a, b, tx);
                return;
            }
            app.settle(tx);
            app.tab_from = None;
            let from = app.sel().active;
            let extend = d.press_mods.shift;
            let hold = match zone {
                Zone::Corner => {
                    app.select(Pos::new(0, 0), Pos::new(last_col, last_row));
                    return;
                }
                Zone::Gutter => {
                    app.select(
                        Pos::new(0, if extend { from.row } else { p.row }),
                        Pos::new(last_col, p.row),
                    );
                    Hold::Rows
                }
                Zone::Strip if letters => {
                    app.select(
                        Pos::new(if extend { from.col } else { p.col }, 0),
                        Pos::new(p.col, last_row),
                    );
                    Hold::Columns
                }
                _ => {
                    app.select(if extend { from } else { p }, p);
                    if d.clicks == 2 {
                        app.begin_edit(Place::Cell, None, tx);
                        return;
                    }
                    Hold::Select
                }
            };
            app.hold = Some(hold);
        }
        Phase::Move => {
            let active = app.sel().active;
            match app.hold {
                Some(Hold::Select) => app.select(active, p),
                Some(Hold::Columns) => {
                    app.select(Pos::new(active.col, 0), Pos::new(p.col, last_row))
                }
                Some(Hold::Rows) => app.select(Pos::new(0, active.row), Pos::new(last_col, p.row)),
                Some(Hold::Point(a)) if a != p || app.can_point() => app.point_at(a, p, tx),
                _ => return,
            }
            follow(app, d, p, tx);
        }
        Phase::Up => app.hold = None,
    }
}

/// Keeps scrolling while a drag is held past the grid's edge.
fn follow(app: &mut App, d: &Drag, p: Pos, tx: &mut Tx) {
    let [x, y, w, h] = app.viewport;
    let [px, py] = d.window;
    let still = if app.scroll.get()[0] > 0.0 {
        frozen(app).1
    } else {
        0.0
    };
    let outside = px < x + GUTTER + still
        || px > x + w
        || py < y + lift(app).0 + strip_height(app)
        || py > y + h;
    let to = match app.hold {
        Some(Hold::Columns) => Pos::new(p.col, visible(app).rows.0),
        Some(Hold::Rows) => Pos::new(visible(app).cols.0, p.row),
        _ => p,
    };
    if outside {
        reveal(app, to, tx);
        tx.drag_repeat_after(std::time::Duration::from_millis(40));
    }
}

/// The block the fill handle would cover with the pointer over `p`: the source grown along
/// whichever axis the pointer is furthest along.
fn fill_target(src: Rect, p: Pos) -> Rect {
    let past = |at: u32, lo: u32, hi: u32| {
        if at < lo {
            lo - at
        } else {
            at.saturating_sub(hi)
        }
    };
    let down = past(p.row, src.min.row, src.max.row);
    let across = past(p.col, src.min.col, src.max.col);
    if down == 0 && across == 0 {
        src
    } else if down >= across {
        Rect::new(
            Pos::new(src.min.col, src.min.row.min(p.row)),
            Pos::new(src.max.col, src.max.row.max(p.row)),
        )
    } else {
        Rect::new(
            Pos::new(src.min.col.min(p.col), src.min.row),
            Pos::new(src.max.col.max(p.col), src.max.row),
        )
    }
}

fn fill_drag(app: &mut App, d: &mut Drag, tx: &mut Tx) {
    let src = app.sel().rect();
    let p = cell_at(app, d.window[0], d.window[1], Zone::Body);
    match d.phase {
        Phase::Down => app.hold = Some(Hold::Fill(src)),
        Phase::Move => {
            app.hold = Some(Hold::Fill(fill_target(src, p)));
            follow(app, d, p, tx);
        }
        Phase::Up => {
            if let Some(Hold::Fill(dst)) = app.hold.take()
                && dst != src
                && !d.cancelled
            {
                app.change(tx, |s| s.fill(src, dst));
                app.select(dst.min, dst.max);
            }
        }
    }
}

fn resize(app: &mut App, d: &mut Drag, tx: &mut Tx, col: u32) {
    match d.phase {
        Phase::Down if d.clicks == 2 => {
            let w = fitted_width(app, col);
            app.change(tx, |s| s.set_width(col, w));
        }
        Phase::Down => {
            app.hold = Some(Hold::Resize {
                col,
                from: app.sheet().width(col),
            })
        }
        Phase::Move => {
            if let Some(Hold::Resize { from, .. }) = app.hold {
                app.doc_mut().sheet.set_width(col, from + d.dx);
                measure(app);
                app.band = band(app);
                tx.instant();
            }
        }
        Phase::Up => {
            // The drag changed the width as it went; replay it as one change to undo.
            if let Some(Hold::Resize { from, .. }) = app.hold.take() {
                let to = app.sheet().width(col);
                if to != from {
                    app.doc_mut().sheet.set_width(col, from);
                    app.change(tx, |s| s.set_width(col, to));
                }
                tx.instant();
            }
        }
    }
}

fn fitted_width(app: &App, col: u32) -> f32 {
    let sheet = app.sheet();
    let all = Rect::new(Pos::new(col, 0), Pos::new(col, sheet.rows()));
    let widest = sheet
        .filled(all)
        .into_iter()
        .map(|p| {
            let style = sheet.style(p);
            let size = style.size.map_or(13.0, f32::from);
            sized_width(&app.calc.display(sheet, p), style.bold, size)
        })
        .fold(0.0, f32::max);
    if widest == 0.0 {
        crate::engine::sheet::DEFAULT_COL_WIDTH
    } else {
        widest + 2.0 * PAD + 4.0
    }
}

fn context_menu(app: &mut App, at: PointerPress, tx: &mut Tx, zone: Zone) {
    let p = cell_at(app, at.x, at.y, zone);
    app.settle(tx);
    let sheet = app.sheet();
    let last = Pos::new(sheet.cols() - 1, sheet.rows() - 1);
    let letters = zone == Zone::Strip && at.y - app.viewport[1] - lift(app).0 < HEAD_H;
    if !app.sel().rect().contains(p) {
        match zone {
            Zone::Gutter => app.select(Pos::new(0, p.row), Pos::new(last.col, p.row)),
            _ if letters => app.select(Pos::new(p.col, 0), Pos::new(p.col, last.row)),
            _ => app.select(p, p),
        }
    }
    tx.popup_menu(actions::cell_menu(app), at, |s: &mut App, id, tx| {
        if let Some(id) = id {
            s.command(id, tx);
        }
    });
}

/// Which cells a layer shows, and where they sit.
#[derive(Clone, Copy)]
struct Layer<'a> {
    app: &'a App,
    cols: (u32, u32),
    rows: (u32, u32),
    /// The header row, which sits under the column letters.
    head: bool,
}

impl Layer<'_> {
    fn y(&self, row: u32) -> f32 {
        if self.head {
            HEAD_H
                + if row == 0 {
                    0.0
                } else {
                    row_height(self.app, 0)
                }
        } else {
            row_y(self.app, row)
        }
    }
}

fn boxed(app: &App, layer: Layer<'_>, r: Rect) -> El {
    let sheet = app.sheet();
    let x = col_x(sheet, r.min.col);
    let w = col_x(sheet, r.max.col + 1) - x;
    let top = r.min.row.max(layer.rows.0);
    el().absolute(x, layer.y(top))
        .size(w, layer.y(r.max.row + 1) - layer.y(top))
        .inert()
}

/// Whether any of `r` is in the layer's rows.
fn meets(layer: Layer<'_>, r: Rect) -> bool {
    r.min.row < layer.rows.1
        && r.max.row >= layer.rows.0
        && r.min.col < layer.cols.1
        && r.max.col >= layer.cols.0
}

/// Fills, text, ruling, selection and editor for one layer's rows. The header row and the
/// scrolling body are each a layer.
fn layer(app: &App, t: &Theme, hair: f32, layer: Layer<'_>) -> Vec<El> {
    let sheet = app.sheet();
    let cols = layer.cols;
    let hidden = app.calc.hidden();
    let in_view = |row: u32| !hidden.contains(row);
    let (x0, x1) = (col_x(sheet, cols.0), col_x(sheet, cols.1));
    let (y0, y1) = (layer.y(layer.rows.0), layer.y(layer.rows.1));
    let mut out = Vec::new();

    let look = &sheet.look;
    let end = sheet.data();
    let wide = sheet.used().0;
    if look.stripes && !layer.head {
        let w = col_x(sheet, wide.clamp(cols.0, cols.1)) - x0;
        for row in (layer.rows.0..layer.rows.1.min(end.1)).filter(|r| in_view(*r)) {
            if place(app, row) % 2 == 1 {
                out.push(
                    el().absolute(x0, layer.y(row))
                        .size(w, row_height(app, row))
                        .fill(t.stripe(look.accent)),
                );
            }
        }
    }
    if let Some(accent) = look.accent.filter(|_| sheet.header && layer.rows.0 == 0) {
        let w = col_x(sheet, wide.clamp(cols.0, cols.1)) - x0;
        out.push(
            el().absolute(x0, layer.y(0))
                .size(w, row_height(app, 0))
                .fill(t.solid(accent).0),
        );
    }
    let editing = app.editing.as_ref().map(|e| e.pos);
    let (mut texts, mut lines) = (Vec::new(), Vec::new());
    let mut x = x0;
    for c in cols.0..cols.1 {
        let w = sheet.width(c);
        if w == 0.0 {
            continue;
        }
        let rows = Pos::new(c, layer.rows.0)..Pos::new(c, layer.rows.1);
        let fill = |p: Pos, color: Color| {
            el().absolute(x - hair, layer.y(p.row) - hair)
                .size(w + hair, row_height(app, p.row) + hair)
                .fill(color)
        };
        for (p, cell) in sheet.cells().range(rows.clone()) {
            if let Some(tint) = cell.style.fill.filter(|_| in_view(p.row)) {
                let face = if cell.style.solid {
                    t.solid(tint).0
                } else {
                    t.fill(tint)
                };
                out.push(fill(*p, face));
            }
            if let Some(line) = cell.style.line.filter(|_| in_view(p.row)) {
                let (y, h) = (layer.y(p.row), row_height(app, p.row));
                let mut rule = |x: f32, y: f32, w: f32, h: f32| {
                    lines.push(el().absolute(x, y).size(w, h).fill(t.muted));
                };
                if line != Line::Below {
                    rule(x - hair, y - 1.0, w + hair, 1.0);
                }
                if line != Line::Above {
                    rule(x - hair, y + h - 1.0, w + hair, 1.0);
                }
                if line == Line::Box {
                    rule(x - hair, y - 1.0, 1.0, h);
                    rule(x + w - 1.0, y - 1.0, 1.0, h);
                }
            }
        }
        if c < wide {
            for row in (layer.rows.0..layer.rows.1).filter(|r| in_view(*r)) {
                let p = Pos::new(c, row);
                let wear = app.calc.top.wear(p);
                if let Some(tint) = wear.fill {
                    let face = if wear.solid {
                        t.solid(tint).0
                    } else {
                        t.fill(tint)
                    };
                    out.push(fill(p, face));
                }
            }
        }
        out.extend(drawn(app, t, layer, c, x, w));
        for p in app.marked.range(rows.clone()).filter(|p| in_view(p.row)) {
            out.push(fill(*p, t.fill(Tint::Yellow)));
        }
        // Results, which a formula may put in cells of their own.
        for (p, _) in app
            .calc
            .values()
            .range(rows)
            .filter(|(p, _)| in_view(p.row))
        {
            if editing != Some(*p) {
                texts.push(cell_text(app, t, *p, x, layer.y(p.row), w));
            }
        }
        x += w;
    }
    // Over the fills, so a filled cell keeps its lines. A fill reaches over the line before it,
    // so between two fills the line darkens the one to the right or below.
    if !look.bare {
        for row in (layer.rows.0..layer.rows.1).filter(|r| in_view(*r)) {
            out.push(
                el().absolute(x0, layer.y(row) + row_height(app, row) - hair)
                    .size(x1 - x0, hair)
                    .fill(t.line),
            );
        }
        let mut x = x0;
        for c in cols.0..cols.1 {
            // A hidden column has no line of its own: see-through ones would add up on one spot.
            if sheet.width(c) > 0.0 {
                x += sheet.width(c);
                out.push(el().absolute(x - hair, y0).size(hair, y1 - y0).fill(t.line));
            }
        }
    }
    // Long text entered left of the view still runs into it.
    for row in (layer.rows.0..layer.rows.1).filter(|r| in_view(*r) && sheet.freeze == 0) {
        let before = sheet
            .cells()
            .range(Pos::new(0, row)..Pos::new(cols.0, row))
            .next_back()
            .is_some();
        if before
            && sheet.input(Pos::new(cols.0, row)).is_empty()
            && let Some(p) = (0..cols.0)
                .rev()
                .map(|c| Pos::new(c, row))
                .find(|p| !sheet.input(*p).is_empty())
            && sheet.width(p.col) > 0.0
        {
            texts.push(cell_text(
                app,
                t,
                p,
                col_x(sheet, p.col),
                layer.y(row),
                sheet.width(p.col),
            ));
        }
    }
    out.extend(lines);
    out.extend(texts);
    out.extend(marks(app, t, layer));
    if let Some(e) = &app.editing
        && meets(layer, Rect::cell(e.pos))
    {
        out.push(editor(app, t, layer, e.pos, e.place));
    }
    out
}

/// The bars or shades behind a column's numbers.
fn drawn(app: &App, t: &Theme, layer: Layer<'_>, col: u32, x: f32, w: f32) -> Vec<El> {
    let sheet = app.sheet();
    let mut out = Vec::new();
    let (Some(k), Some(&(lo, hi))) = (sheet.look.columns.get(&col), app.calc.top.scales.get(&col))
    else {
        return out;
    };
    let tint = k.color.or(sheet.look.accent).unwrap_or(Tint::Blue);
    let first = layer.rows.0.max(first_row(sheet));
    let last = layer.rows.1.min(sheet.data().1);
    for row in (first..last).filter(|r| !app.calc.hidden().contains(*r)) {
        let Some(n) = app.calc.value(Pos::new(col, row)).number() else {
            continue;
        };
        let (y, mut h) = (layer.y(row), row_height(app, row));
        if k.show == Some(Show::Heat) {
            let part = if hi > lo { (n - lo) / (hi - lo) } else { 0.5 };
            let face = t.bg.mix(
                t.mark(tint),
                0.06 + if t.dark { 0.32 } else { 0.5 } * part as f32,
            );
            out.push(el().absolute(x, y).size(w, h).fill(face));
            continue;
        }
        let most = hi.abs().max(lo.abs());
        if most == 0.0 || n == 0.0 {
            continue;
        }
        h = line_height(app, row);
        let long = (w - 6.0) * (n.abs() / most) as f32;
        let tint = if n < 0.0 { Tint::Red } else { tint };
        out.push(
            el().absolute(x + 3.0, y + 4.0)
                .size(long.max(2.0), h - 9.0)
                .radius(t.r(3.0))
                .fill(t.fill(tint).mix(t.ink(tint), 0.16)),
        );
    }
    out
}

fn cell_text(app: &App, t: &Theme, p: Pos, x: f32, y: f32, w: f32) -> El {
    let sheet = app.sheet();
    let mut style = sheet.style(p);
    let computed = app.calc.values().get(&p);
    let value = computed.map_or(&Value::Empty, |c| &c.value);
    let mut shown = app.calc.display(sheet, p);
    // A file can't say how its headings look, so they look like headings.
    let heading = sheet.header && p.row == 0;
    let head = sheet.file.is_some() && heading;
    let wear = app.calc.top.wear(p);
    style.bold |= head || wear.bold;
    style.color = wear.color.or(style.color);
    if wear.fill.is_some() {
        (style.fill, style.solid) = (wear.fill, wear.solid);
    }
    let high = line_height(app, p.row);
    if let Value::Spark(ns) = value {
        let ink = match (style.color, style.fill) {
            (Some(tint), _) => t.ink(tint),
            (None, Some(_)) => t.text_on(style.fill),
            (None, None) => t.accent,
        };
        return canvas(spark(ns, w, high, ink))
            .key(p.to_string())
            .label(shown)
            .absolute(x, y)
            .size(w, high)
            .inert();
    }
    let dress = sheet.look.columns.get(&p.col);
    if let Some(title) = dress.and_then(|k| k.title.as_ref()).filter(|_| heading) {
        shown.clone_from(title);
    }
    let size = style.size.map_or(13.0, f32::from);
    let width = |s: &str| sized_width(s, style.bold, size);
    let align = style.align.unwrap_or(match value {
        _ if head && is_numeric(app, p.col) => HAlign::Right,
        Value::Num(_) | Value::Money(..) => HAlign::Right,
        Value::Bool(_) | Value::Err(_) => HAlign::Center,
        _ => HAlign::Left,
    });
    let several = wrapped(app, p).filter(|l| l.len() > 1);
    let need = if several.is_some() {
        0.0
    } else {
        width(&shown)
    };
    if app.is_link(p)
        && let Some(lead) = app.lead(p)
    {
        return link(t, p, lead, [x, y, w, high]);
    }
    let room = w - 2.0 * PAD;
    let (mut x, mut w) = (x, w);
    if let Value::Num(_) | Value::Money(..) = value {
        if need > room {
            shown = squeeze(
                value,
                computed.map_or(Format::Auto, |c| c.format),
                style
                    .decimals
                    .or_else(|| sheet.columns.get(&p.col).and_then(|c| c.decimals)),
                room,
                &width,
            );
        }
    } else if need > room && align != HAlign::Center {
        // Text runs on over empty neighbours.
        let free = |c: u32| {
            let q = Pos::new(c, p.row);
            !app.calc.values().contains_key(&q) && app.editing.as_ref().is_none_or(|e| e.pos != q)
        };
        let mut c = p.col;
        while need > w - 2.0 * PAD && !head {
            if align == HAlign::Right {
                if c == 0 || !free(c - 1) {
                    break;
                }
                c -= 1;
                x -= sheet.width(c);
            } else {
                c += 1;
                if c >= sheet.cols() || !free(c) {
                    break;
                }
            }
            w += sheet.width(c);
        }
    }
    let ink = match (value, style.color) {
        (Value::Err(_), _) => t.danger,
        (_, Some(tint)) => t.ink(tint),
        _ => match (style.fill, dress.and_then(|k| k.show), value.number()) {
            (Some(fill), ..) if style.solid => t.solid(fill).1,
            _ if heading && sheet.look.accent.is_some() => {
                t.solid(sheet.look.accent.unwrap_or(Tint::Accent)).1
            }
            (_, Some(Show::Signs), Some(n)) if n < 0.0 => t.ink(Tint::Red),
            (_, Some(Show::Signs), Some(n)) if n > 0.0 => t.ink(Tint::Green),
            _ => t.text_on(style.fill),
        },
    };
    if let (Some(k), Value::Text(s)) = (dress, value)
        && k.show == Some(Show::Badges)
        && !heading
        && p.row < sheet.data().1
        && !s.trim().is_empty()
    {
        let tint = (app.calc.top.badges.get(&p.col))
            .and_then(|all| all.get(&s.trim().to_lowercase()))
            .copied()
            .unwrap_or(Tint::Gray);
        let long = (sized_width(&shown, false, 11.0) + 18.0).min(w - 6.0);
        return el()
            .key(p.to_string())
            .absolute(x + 4.0, y + (high - 18.0) / 2.0)
            .size(long, 18.0)
            .radius(t.r(9.0))
            .fill(t.fill(tint))
            .center()
            .child(
                text(shown)
                    .font(font(11.0, 600.0))
                    .color(t.ink(tint))
                    .truncate(),
            )
            .inert();
    }
    let side = match align {
        HAlign::Left => Align::Start,
        HAlign::Center => Align::Center,
        HAlign::Right => Align::End,
    };
    let face = cell_font(style.bold, style.italic, style.size);
    if let Some(lines) = several {
        let block = el()
            .key(p.to_string())
            .label(shown)
            .absolute(x, y)
            .size(w, row_height(app, p.row));
        let pad = (ROW_H - LINE_H) / 2.0;
        return block
            .children(lines.into_iter().enumerate().map(|(i, line)| {
                text(line)
                    .font(face)
                    .color(ink)
                    .align(side)
                    .align_y(Align::Center)
                    .absolute(PAD, pad + i as f32 * LINE_H)
                    .size(w - 2.0 * PAD, LINE_H)
            }))
            .inert();
    }
    let e = text(shown)
        .key(p.to_string())
        .font(face)
        .color(ink)
        .align(side)
        .align_y(Align::Center)
        .truncate_fade()
        .absolute(x, y)
        .size(w, high)
        .px(PAD);
    e.inert()
}

/// A cell that opens what it names.
fn link(t: &Theme, p: Pos, lead: Lead, [x, y, w, h]: [f32; 4]) -> El {
    let ink = t.ink(Tint::Accent);
    let long = sized_width(&lead.name, false, 13.0) + 20.0;
    let to = lead.to;
    row()
        .key(p.to_string())
        .role("link")
        .label(lead.name.clone())
        .absolute(x + PAD, y + 3.0)
        .size(long.min(w - 2.0 * PAD), h - 7.0)
        .gap(3.0)
        .items_center()
        .radius(t.r(4.0))
        .cursor(Cursor::Pointer)
        .hover(t.hover)
        .child(
            text(lead.name)
                .font(cell_font(false, false, None))
                .color(ink)
                .truncate()
                .min_w(0.0),
        )
        .child(icon(&icons::GO, 12.0).color(ink))
        .on_press(move |s: &mut App, tx: &mut Tx| s.follow(&to, tx))
}

/// Whether a file's column holds numbers, which its heading then lines up with.
fn is_numeric(app: &App, col: u32) -> bool {
    let sheet = app.sheet();
    let shape = sheet.columns.get(&col).copied().unwrap_or_default();
    match shape.format {
        Format::Text => return false,
        Format::Auto if shape.money == Money::None => {}
        _ => return true,
    }
    (1..sheet.data().1.min(50))
        .map(|r| app.calc.value(Pos::new(col, r)))
        .find(|v| *v != Value::Empty)
        .is_some_and(|v| v.number().is_some())
}

/// A line through `ns` across a cell `w` wide and `h` high, flat when there is only one.
fn spark(ns: &[f64], w: f32, h: f32, ink: Color) -> Shape {
    const MARGIN: f32 = 6.0;
    let (left, right) = (PAD, (w - PAD).max(PAD));
    let step = (right - left) / (ns.len().max(2) - 1) as f32;
    let mut points: Vec<[f32; 2]> = (value::heights(ns).into_iter().enumerate())
        .map(|(i, at)| {
            let y = MARGIN + (h - 2.0 * MARGIN) * (1.0 - at as f32);
            [left + step * i as f32, y]
        })
        .collect();
    if let [[_, y]] = points[..] {
        points.push([right, y]);
    }
    Shape::new().stroke(points, 1.5, ink)
}

/// A number too wide for its column, with fewer decimals until it fits, or `###`.
fn squeeze(
    value: &Value,
    format: Format,
    decimals: Option<u8>,
    room: f32,
    width: &impl Fn(&str) -> f32,
) -> String {
    if let (Value::Num(n), Format::Auto, None) = (value, format, decimals) {
        let n = *n;
        for digits in (1..10).rev() {
            let s = value::general(n, digits);
            let whole = s
                .trim_start_matches('-')
                .split('.')
                .next()
                .map_or(0, str::len);
            if whole > digits {
                break;
            }
            if width(&s) <= room {
                return locale::current().number(&s);
            }
        }
    }
    let shown = value::display(value, format, decimals);
    // The width is an estimate, so allow a little over before giving up on the number.
    if width(&shown) <= room + 5.0 {
        shown
    } else {
        "###".into()
    }
}

/// The selection, the fill preview, the copied block, and references in the open formula.
fn marks(app: &App, t: &Theme, layer: Layer<'_>) -> Vec<El> {
    let mut out = Vec::new();
    if app.picture {
        return out;
    }
    let sel = app.sel();
    let r = sel.rect();
    if let Some(c) = &app.clip
        && c.doc == app.doc().id
        && meets(layer, c.rect)
    {
        out.push(
            boxed(app, layer, c.rect)
                .key("copied")
                .border(1.0, t.accent.alpha(0.55))
                .radius(t.r(2.0)),
        );
    }
    if let Some(e) = &app.editing {
        if app.input.text.starts_with('=') {
            for (i, (reference, _)) in parse::references(&app.input.text).iter().enumerate() {
                let r = app.sheet().trim(clamp(app, reference.rect()));
                if meets(layer, r) {
                    let c = t.reference(i);
                    out.push(
                        boxed(app, layer, r)
                            .key(format!("ref-{i}"))
                            .fill(c.alpha(0.08))
                            .border(1.5, c)
                            .radius(t.r(2.0)),
                    );
                }
            }
        }
        if e.place == Place::Bar && meets(layer, Rect::cell(e.pos)) {
            out.push(
                boxed(app, layer, Rect::cell(e.pos))
                    .key("selection")
                    .border(2.0, t.accent)
                    .radius(t.r(2.0)),
            );
        }
        return out;
    }
    let handle = handle_corner(app).map(|p| (col_x(app.sheet(), p.col + 1), layer.y(p.row + 1)));
    // A handle on the frozen header row hangs below it: `view` draws the top over the header's
    // divider, and the body draws the rest, pinned under the header as the rows scroll.
    let frozen = app.sheet().header && r.max.row == 0;
    if frozen
        && !layer.head
        && (layer.cols.0..layer.cols.1).contains(&r.max.col)
        && let Some(at) = handle
    {
        out.push(
            fill_handle(t, at)
                .key("fill-handle-below")
                .sticky_top(strip_height(app) - 8.0),
        );
    }
    if !meets(layer, r) {
        return out;
    }
    if !r.is_single() {
        out.push(
            boxed(app, layer, r)
                .key("range")
                .fill(t.accent.alpha(if t.dark { 0.16 } else { 0.09 })),
        );
        if meets(layer, Rect::cell(sel.active)) {
            let one = boxed(app, layer, Rect::cell(sel.active));
            out.push(one.key("active").border(1.0, t.accent.alpha(0.6)));
        }
    }
    out.push(
        boxed(app, layer, r)
            .key("selection")
            .border(2.0, t.accent)
            .radius(t.r(2.0)),
    );
    if let Some(Hold::Fill(dst)) = app.hold
        && meets(layer, dst)
    {
        out.push(
            boxed(app, layer, dst)
                .key("fill")
                .fill(t.accent.alpha(0.06))
                .border(1.0, t.accent)
                .radius(t.r(2.0)),
        );
    }
    if r.is_single() {
        out.extend(hint(app, t, layer, sel.active));
    }
    if !frozen
        && meets(layer, Rect::cell(r.max))
        && let Some(at) = handle
    {
        out.push(fill_handle(t, at).key("fill-handle").label("Fill handle"));
    }
    out
}

/// What the selected cell offers beside its text: a list to pick from, or the way to the table
/// its number comes from.
fn hint(app: &App, t: &Theme, layer: Layer<'_>, p: Pos) -> Option<El> {
    let sheet = app.sheet();
    let picks = app.can_pick(p);
    let lead = if picks || app.is_link(p) {
        None
    } else {
        app.lead(p)
    };
    let right = col_x(sheet, p.col) + sheet.width(p.col);
    let y = layer.y(p.row) + (line_height(app, p.row) - 18.0) / 2.0;
    let button = |key: &'static str, label: String, glyph, x: f32| {
        el().key(key)
            .role("button")
            .label(label.clone())
            .help(label)
            .absolute(x, y)
            .size(18.0, 18.0)
            .center()
            .radius(t.r(4.0))
            .fill(t.bg.mix(t.accent, 0.14))
            .hover(t.hover)
            .cursor(Cursor::Pointer)
            .child(icon(glyph, 13.0).color(t.accent))
    };
    if picks {
        return Some(
            button(
                "pick",
                "Pick from a list".into(),
                &icons::CHEVRON,
                right - 21.0,
            )
            .on_press(|s: &mut App, tx: &mut Tx| s.begin_edit(Place::Cell, None, tx)),
        );
    }
    let lead = lead?;
    // Outside the cell, whose own number it would cover.
    let label = format!("Go to {}", lead.name);
    Some(
        button("follow", label, &icons::GO, right + 5.0)
            .on_press(move |s: &mut App, tx: &mut Tx| s.follow(&lead.to, tx)),
    )
}

/// Where the fill handle goes: the selection's bottom-right cell, unless this is a picture, a cell is open or the
/// selection reaches the last row or column.
fn handle_corner(app: &App) -> Option<Pos> {
    let r = app.sel().rect();
    let whole = r.max.row + 1 == app.sheet().rows() || r.max.col + 1 == app.sheet().cols();
    (!app.picture && app.editing.is_none() && !whole).then_some(r.max)
}

/// A small dot in a larger target, centred on the selection's bottom-right corner at `(x, y)`.
fn fill_handle(t: &Theme, (x, y): (f32, f32)) -> El {
    el().absolute(x - 8.0, y - 8.0)
        .size(14.0, 14.0)
        .center()
        .cursor(Cursor::Crosshair)
        .on_drag(fill_drag)
        .child(
            el().size(8.0, 8.0)
                .radius(t.r(4.0))
                .fill(t.accent)
                .border(1.5, t.bg),
        )
}

fn clamp(app: &App, r: Rect) -> Rect {
    let last = Pos::new(app.sheet().cols() - 1, app.sheet().rows() - 1);
    let cut = |p: Pos| Pos::new(p.col.min(last.col), p.row.min(last.row));
    Rect {
        min: cut(r.min),
        max: cut(r.max),
    }
}

fn editor(app: &App, t: &Theme, layer: Layer<'_>, p: Pos, place: Place) -> El {
    let sheet = app.sheet();
    let style = sheet.style(p);
    let (x, y, w) = (col_x(sheet, p.col), layer.y(p.row), sheet.width(p.col));
    // Typing in the cell covers its fill.
    let fill = style.fill.filter(|_| place == Place::Bar);
    let ink = style.color.map_or(t.text_on(fill), |c| t.ink(c));
    if place == Place::Bar {
        let shown = text(app.input.text.clone())
            .font(cell_font(style.bold, style.italic, style.size))
            .color(ink);
        return shown
            .truncate_fade()
            .align_y(Align::Center)
            .absolute(x, y)
            .size(w, line_height(app, p.row))
            .px(PAD)
            .inert();
    }
    // Grows with its text, to the edge of the view.
    let edge = app.scroll.get()[0] + app.viewport[2] - GUTTER - 8.0;
    let size = style.size.map_or(13.0, f32::from);
    let want = sized_width(&app.input.text, style.bold, size) + 2.0 * PAD + 16.0;
    let w = want.min(edge - x).max(w);
    el().key("editor")
        .absolute(x - 1.0, y - 1.0)
        .size(w + 2.0, line_height(app, p.row) + 2.0)
        .fill(t.bg)
        .border(2.0, t.accent)
        .radius(t.r(4.0))
        .shadow(2.0, 10.0, t.shadow)
        .child(
            text_input(&app.input, cell_font(style.bold, style.italic, style.size))
                .key(Place::Cell.key())
                .label(format!("Edit {p}"))
                .single_line()
                .color(ink)
                .caret(t.accent, t.accent.alpha(0.25))
                .align_y(Align::Center)
                .no_focus_ring()
                .grow(1.0)
                .h_full()
                .px(PAD + 1.0)
                .on_edit(|s: &mut App| &mut s.input)
                .on_input_key(App::edit_key),
        )
}

fn letters(app: &App, t: &Theme, cols: (u32, u32)) -> Vec<El> {
    let sheet = app.sheet();
    let sel = app.sel().rect();
    let mut out = Vec::new();
    let mut x = col_x(sheet, cols.0);
    for c in cols.0..cols.1 {
        let w = sheet.width(c);
        if w == 0.0 {
            continue;
        }
        let on = !app.picture && (sel.min.col..=sel.max.col).contains(&c);
        out.push(
            heading(t, on, col_name(c))
                .key(format!("col-{c}"))
                .label(format!("Column {}", col_name(c)))
                .absolute(x, 0.0)
                .size(w, HEAD_H),
        );
        if let Some(f) = sheet.filters.get(&c) {
            out.push(
                el().key(format!("filter-{c}"))
                    .role("button")
                    .label(format!("Filtered: {f}"))
                    .help(format!("Filtered: {f}"))
                    .absolute(x + w - 21.0, 4.0)
                    .size(16.0, 16.0)
                    .center()
                    .radius(t.r(4.0))
                    .fill(t.accent.alpha(0.18))
                    .child(icon(&icons::FUNNEL, 11.0).color(t.accent))
                    .on_press(move |s: &mut App, tx: &mut Tx| {
                        let menu = actions::filter_menu(s, c);
                        let anchor = format!("filter-{c}");
                        tx.popup_menu(menu, anchor.as_str(), |s: &mut App, id, tx| {
                            if let Some(id) = id {
                                s.command(id, tx);
                            }
                        });
                    }),
            );
        }
        if !app.picture && ((c > 0 && sheet.is_hidden(c - 1)) || sheet.is_hidden(c + 1)) {
            // Where columns are left out.
            let at = if sheet.is_hidden(c + 1) {
                x + w - 1.0
            } else {
                x
            };
            out.push(
                el().absolute(at, 5.0)
                    .size(2.0, HEAD_H - 10.0)
                    .fill(t.accent),
            );
        }
        x += w;
        out.push(
            el().key(format!("resize-{c}"))
                .absolute(x - 5.0, 0.0)
                .size(9.0, HEAD_H)
                .center()
                .cursor(Cursor::ResizeColumn)
                .hover_group()
                .on_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| resize(s, d, tx, c))
                .child(
                    el().size(2.0, HEAD_H - 8.0)
                        .radius(t.r(1.0))
                        .fill(t.accent)
                        .group_opacity(0.0, 1.0),
                ),
        );
    }
    out
}

fn heading(t: &Theme, on: bool, label: String) -> El {
    let (ink, weight) = if on {
        (t.accent, 600.0)
    } else {
        (t.muted, 500.0)
    };
    let e = text(label)
        .font(font(11.0, weight))
        .color(ink)
        .align(Align::Center)
        .align_y(Align::Center);
    if on {
        e.fill(t.accent.alpha(if t.dark { 0.18 } else { 0.10 }))
    } else {
        e
    }
}

pub fn view(app: &App, t: &Theme, kit: &Kit, hair: f32) -> El {
    let sheet = app.sheet();
    let sel = app.sel().rect();
    let (width, top) = (col_x(sheet, sheet.cols()), strip_height(app));
    let height = body_height(app);
    let above = top::height(app);
    let (still, still_w) = frozen(app);
    let moving = (app.band.cols.0.max(still), app.band.cols.1.max(still));
    let part = |cols, head| Layer {
        app,
        cols,
        rows: if head { (0, 1) } else { app.band.rows },
        head,
    };
    let rule = |x: f32, y: f32, w: f32, h: f32, c: Color| el().absolute(x, y).size(w, h).fill(c);

    let body = el()
        .key("cells")
        .role("grid")
        .label("Cells")
        .absolute(GUTTER, 0.0)
        .size(width, height)
        .cursor(Cursor::Default)
        .on_drag(|s: &mut App, d: &mut Drag, tx: &mut Tx| pointer(s, d, tx, Zone::Body))
        .on_secondary_press(|s: &mut App, at, tx| context_menu(s, at, tx, Zone::Body))
        .children(layer(app, t, hair, part(moving, false)));

    let hidden = app.calc.hidden();
    let shown_rows = (app.band.rows.0..app.band.rows.1).filter(|r| !hidden.contains(*r));
    let numbers = shown_rows.map(|r| {
        let y = row_y(app, r);
        let on = !app.picture && (sel.min.row..=sel.max.row).contains(&r);
        heading(t, on, (r + 1).to_string())
            .key(format!("row-{r}"))
            .label(format!("Row {}", r + 1))
            .absolute(0.0, y)
            // Level with the first line of a long text.
            .pb(row_height(app, r) - line_height(app, r))
            .size(GUTTER, row_height(app, r))
    });
    let mut gutter = el()
        .key("gutter")
        .size(GUTTER + still_w, height)
        .fill(t.header)
        .sticky_left(0.0)
        .on_drag(|s: &mut App, d: &mut Drag, tx: &mut Tx| pointer(s, d, tx, Zone::Gutter))
        .on_secondary_press(|s: &mut App, at, tx| context_menu(s, at, tx, Zone::Gutter))
        .children(numbers)
        .child(rule(GUTTER - hair, 0.0, hair, height, t.edge));
    if still > 0 {
        // Columns that stay sit on top of the ones that scroll under them.
        gutter = gutter
            .child(
                el().key("frozen")
                    .absolute(GUTTER, 0.0)
                    .size(still_w, height)
                    .fill(t.bg)
                    .clip_soft(0.0)
                    .cursor(Cursor::Default)
                    .on_drag(|s: &mut App, d: &mut Drag, tx: &mut Tx| pointer(s, d, tx, Zone::Body))
                    .on_secondary_press(|s: &mut App, at, tx| context_menu(s, at, tx, Zone::Body))
                    .children(layer(app, t, hair, part((0, still), false))),
            )
            .child(rule(
                GUTTER + still_w - hair,
                0.0,
                2.0 * hair,
                height,
                t.edge,
            ));
    }

    let mut strip = el()
        .key("strip")
        .absolute(GUTTER, 0.0)
        .size(width, top)
        .clip_soft(0.0)
        .on_drag(|s: &mut App, d: &mut Drag, tx: &mut Tx| pointer(s, d, tx, Zone::Strip))
        .on_secondary_press(|s: &mut App, at, tx| context_menu(s, at, tx, Zone::Strip))
        .children(letters(app, t, moving));
    if sheet.header {
        strip = strip
            .child(rule(0.0, HEAD_H - hair, width, hair, t.edge))
            .children(layer(app, t, hair, part(moving, true)));
    }
    let mut corner = el()
        .key("corner")
        .label("Select all")
        .size(GUTTER + still_w, top)
        .fill(t.header)
        .sticky_left(0.0)
        .on_drag(|s: &mut App, d: &mut Drag, tx: &mut Tx| pointer(s, d, tx, Zone::Corner))
        .child(rule(GUTTER - hair, 0.0, hair, top, t.edge));
    if sheet.header {
        let on = !app.picture && sel.min.row == 0;
        corner = corner
            .child(
                heading(t, on, "1".into())
                    .absolute(0.0, HEAD_H)
                    .size(GUTTER, row_height(app, 0)),
            )
            .child(rule(0.0, HEAD_H - hair, GUTTER, hair, t.edge));
    }
    if still > 0 {
        let mut pane = el()
            .key("frozen-strip")
            .absolute(GUTTER, 0.0)
            .size(still_w, top)
            .fill(if sheet.header { t.bg } else { t.header })
            .clip_soft(0.0)
            .on_drag(|s: &mut App, d: &mut Drag, tx: &mut Tx| pointer(s, d, tx, Zone::Strip))
            .on_secondary_press(|s: &mut App, at, tx| context_menu(s, at, tx, Zone::Strip))
            .child(rule(0.0, 0.0, still_w, HEAD_H, t.header))
            .children(letters(app, t, (0, still)));
        if sheet.header {
            pane = pane
                .child(rule(0.0, HEAD_H - hair, still_w, hair, t.edge))
                .children(layer(app, t, hair, part((0, still), true)));
        }
        corner =
            corner
                .child(pane)
                .child(rule(GUTTER + still_w - hair, 0.0, 2.0 * hair, top, t.edge));
    }
    corner = corner.child(rule(0.0, top - hair, GUTTER + still_w, hair, t.edge));

    let mut head = el()
        .key("head")
        .size(GUTTER + width, top)
        .fill(if sheet.header { t.bg } else { t.header })
        .sticky_top(0.0)
        .child(
            el().absolute(0.0, 0.0)
                .size(GUTTER + width, HEAD_H)
                .fill(t.header),
        )
        .child(strip)
        .child(rule(0.0, top - hair, GUTTER + width, hair, t.edge));
    // The top of a handle on the header row, over the divider. One on a column that stays goes on
    // the corner, which covers the others.
    if sheet.header
        && let Some(p) = handle_corner(app).filter(|p| p.row == 0)
    {
        let x = GUTTER + col_x(sheet, p.col + 1);
        let top_half = el()
            .absolute(x - 8.0, top - 8.0)
            .size(14.0, 8.0)
            .clip_soft(0.0)
            .child(
                fill_handle(t, (8.0, 8.0))
                    .key("fill-handle")
                    .label("Fill handle"),
            );
        if p.col < still {
            corner = corner.child(top_half);
        } else {
            head = head.child(top_half);
        }
    }

    let content = col()
        .key("sheet")
        .w((GUTTER + width).max(if above > 0.0 { app.viewport[2] } else { 0.0 }))
        .h(above + top + height)
        .children(top::view(app, t))
        .child(head.child(corner))
        .child(
            el().key("rows")
                .size(GUTTER + width, height)
                .child(body)
                .child(gutter),
        )
        .on_layout_tx(|s: &mut App, _, tx| {
            if band_covers(s) {
                tx.live_only();
            } else {
                s.band = band(s);
                tx.instant();
            }
        })
        // Nothing in the sheet moves or fades: every change lands in the next frame.
        .instant_changes()
        .motion(Spring::NONE);

    let scroll = app.scroll.clone();
    col()
        .key(SCROLLER)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll_xy()
        .on_scroll_offset(move |at| scroll.set([at.offset[0].max(0.0), at.offset[1].max(0.0)]))
        .on_layout_tx(|s: &mut App, r, tx| {
            let same = s.viewport == r;
            // What is above the cells is laid out for this width.
            let refit = s.viewport[2] != r[2] && s.sheet().look.has_top();
            s.viewport = r;
            if same || (band_covers(s) && !refit) {
                tx.live_only();
            } else {
                s.band = band(s);
            }
        })
        .child(content)
        .scroll_bars_xy(kit)
}
