//! `tables export`: a table for people who don't have Tables, as an Excel workbook, a PDF on A4
//! or plain CSV.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use super::args::Args;
use super::pdf::{A4, Page, Picture, Word};
use super::render::{self, DRAWS, Look};
use super::source::Source;
use super::text::{self, count};
use super::{Done, pdf, table_word, xlsx};
use crate::app::now_serial;
use crate::engine::{Pos, date, delimited};
use crate::grid::{GUTTER, HEAD_H, Layout};

/// How many rows one picture has. More could be larger than a graphics card takes.
const PART: usize = 200;
/// Around what is on a page, in points.
const MARGIN: f32 = 36.0;
/// What the title and cards keep free at each side.
const SIDE: f32 = 18.0;
/// The table's largest size on paper, where its usual text is just under 10 points.
const LARGEST: f32 = 0.75;
/// Below this, its text is hard to read on paper.
const SMALL: f32 = 0.42;

pub fn run(a: &Args) -> Done {
    if let Some(part) = std::env::var_os(DRAWS) {
        let part = part.to_string_lossy();
        let (dir, n) = part
            .rsplit_once('|')
            .ok_or("This runs from `tables export`.")?;
        draw_part(a, Path::new(dir), n.parse().unwrap_or(0))?;
        return Ok(0);
    }
    let name = table_word(a)?;
    let to = a
        .get("out")
        .ok_or("Where to? Give a file: tables export prices.csv -o prices.xlsx")?;
    let to = PathBuf::from(to);
    let kind = to.extension().unwrap_or_default().to_string_lossy();
    let s = Source::open(name)?;
    match kind.to_lowercase().as_str() {
        "xlsx" if ["cols", "where", "all"].iter().any(|f| a.has(f)) => {
            return Err(
                "A workbook has the whole table. Hidden columns are hidden there too.".into(),
            );
        }
        "xlsx" => xlsx::write(&s, &to)?,
        "pdf" => return paper(a, &s, &to),
        "csv" => {
            let from = Path::new(name).canonicalize().ok();
            if from.is_some() && from == to.canonicalize().ok() {
                return Err("That is the table itself.".into());
            }
            let (cols, rows) = render::shown(&s, a)?;
            let head = s.sheet.header.then_some(0);
            let line = |r: u32| {
                (cols.iter())
                    .map(|c| s.calc.plain(Pos::new(*c, r)))
                    .collect()
            };
            let text = delimited::write(head.into_iter().chain(rows).map(line), ',') + "\n";
            crate::files::replace(&to, text.as_bytes())
                .map_err(|e| format!("{}: {e}", to.display()))?;
        }
        _ => {
            return Err(format!(
                "{} should end in .xlsx, .pdf or .csv.",
                to.display()
            ));
        }
    }
    text::out(&format!("{}\n", to.display()));
    Ok(0)
}

fn part_files(dir: &Path, n: usize) -> [PathBuf; 2] {
    ["png", "json"].map(|e| dir.join(format!("{n}.{e}")))
}

/// Draws one part of the rows, in a process of its own.
fn draw_part(a: &Args, dir: &Path, n: usize) -> Result<(), String> {
    let mut s = Source::open(table_word(a)?)?;
    let (cols, rows) = render::shown(&s, a)?;
    let rows: Vec<u32> = rows.into_iter().skip(n * PART).take(PART).collect();
    if n > 0 {
        // Only the first has what is above the cells.
        let look = Rc::make_mut(&mut s.sheet.look);
        look.title.clear();
        look.note.clear();
        look.cards.clear();
        look.charts.clear();
    }
    let [picture, about] = part_files(dir, n);
    let look = Look::Plain { dark: false };
    let layout = render::paint(s, &cols, &rows, BTreeSet::new(), look, 2.0, &picture)?;
    let json = serde_json::to_string(&layout).map_err(|e| e.to_string())?;
    std::fs::write(&about, json).map_err(|e| e.to_string())
}

/// A folder that is gone once its pictures are on paper.
struct Temp(PathBuf);

impl Drop for Temp {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

struct Part {
    layout: Layout,
    width: usize,
    rgb: Vec<u8>,
}

impl Part {
    fn read(dir: &Path, n: usize) -> Result<Self, String> {
        let wrong = |e: String| format!("Couldn’t read the drawn table: {e}");
        let [picture, about] = part_files(dir, n);
        let json = std::fs::read_to_string(about).map_err(|e| wrong(e.to_string()))?;
        let layout = serde_json::from_str(&json).map_err(|e| wrong(e.to_string()))?;
        let file = std::fs::File::open(picture).map_err(|e| wrong(e.to_string()))?;
        let mut png = png::Decoder::new(std::io::BufReader::new(file));
        png.set_transformations(png::Transformations::normalize_to_color8());
        let mut read = png.read_info().map_err(|e| wrong(e.to_string()))?;
        let mut bytes = vec![0; read.output_buffer_size().unwrap_or(0)];
        let info = read
            .next_frame(&mut bytes)
            .map_err(|e| wrong(e.to_string()))?;
        let step = info.color_type.samples();
        if step < 3 {
            return Err(wrong("it has no colours".into()));
        }
        let pixels = bytes[..info.buffer_size()].chunks_exact(step);
        Ok(Self {
            layout,
            width: info.width as usize,
            rgb: pixels.flat_map(|p| [p[0], p[1], p[2]]).collect(),
        })
    }

    /// Cuts out a block, given in the table's own measure.
    fn cut(&self, x: [f32; 2], y: [f32; 2]) -> ([u32; 2], Vec<u8>) {
        let k = self.layout.scale;
        let high = self.rgb.len() / 3 / self.width.max(1);
        let px = |v: f32, most: usize| ((v * k).round().max(0.0) as usize).min(most);
        let (x0, x1) = (px(x[0], self.width), px(x[1], self.width));
        let (y0, y1) = (px(y[0], high), px(y[1], high));
        let rows = (y0..y1).flat_map(|y| {
            let row = y * self.width * 3;
            &self.rgb[row + x0 * 3..row + x1 * 3]
        });
        (
            [(x1 - x0) as u32, (y1 - y0) as u32],
            rows.copied().collect(),
        )
    }
}

/// A block of a part, and how far down its page it goes.
struct Piece {
    part: usize,
    x: [f32; 2],
    y: [f32; 2],
    down: f32,
}

/// Lays blocks on pages this high. Rows stay whole, and every page has the headings.
fn lay(parts: &[Layout], high: f32) -> Vec<Vec<Piece>> {
    let mut pages: Vec<Vec<Piece>> = vec![Vec::new()];
    let mut down = 0.0;
    let wide = |l: &Layout| [GUTTER, l.size[0]];
    let head = |l: &Layout| [l.above + HEAD_H, l.above + l.strip];
    for (part, l) in parts.iter().enumerate() {
        let strip = head(l)[1] - head(l)[0];
        if part == 0 {
            if l.above > 0.0 {
                let x = [SIDE, l.size[0] - SIDE];
                let y = [0.0, l.above];
                pages[0].push(Piece { part, x, y, down });
                down = l.above;
            }
            let first: f32 = l.rows.iter().take(3).map(|r| r[1] - r[0]).sum();
            if down > 0.0 && down + strip + first > high {
                pages.push(Vec::new());
                down = 0.0;
            }
            if strip > 0.0 {
                let (x, y) = (wide(l), head(l));
                pages
                    .last_mut()
                    .expect("has one")
                    .push(Piece { part, x, y, down });
                down += strip;
            }
        }
        let mut from = 0;
        while from < l.rows.len() {
            let start = l.rows[from][0];
            // At least one, however high it is.
            let fits = (l.rows[from..].iter())
                .take_while(|r| down + r[1] - start <= high)
                .count();
            if fits == 0 && down > strip {
                pages.push(Vec::new());
                let (x, y) = (wide(l), head(l));
                pages.last_mut().expect("has one").push(Piece {
                    part,
                    x,
                    y,
                    down: 0.0,
                });
                down = strip;
                continue;
            }
            let to = from + fits.max(1);
            let (x, y) = (wide(l), [start, l.rows[to - 1][1]]);
            pages
                .last_mut()
                .expect("has one")
                .push(Piece { part, x, y, down });
            down += y[1] - y[0];
            from = to;
        }
    }
    pages
}

fn paper(a: &Args, s: &Source, to: &Path) -> Done {
    let (cols, rows) = render::shown(s, a)?;
    if cols.is_empty() {
        return Err("There are no columns to put on paper.".into());
    }
    let dir = std::env::temp_dir().join(format!("tables-export-{}", std::process::id()));
    let dir = Temp(dir);
    std::fs::create_dir_all(&dir.0).map_err(|e| format!("{}: {e}", dir.0.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        // What is drawn may be private.
        std::fs::set_permissions(&dir.0, std::fs::Permissions::from_mode(0o700)).ok();
    }
    let mut parts = Vec::new();
    for n in 0..rows.len().div_ceil(PART).max(1) {
        let status = render::again(&format!("{}|{n}", dir.0.display()))?;
        if status != 0 {
            return Ok(status);
        }
        parts.push(Part::read(&dir.0, n)?);
    }
    let layouts: Vec<Layout> = parts.iter().map(|p| p.layout.clone()).collect();
    let wide = layouts.iter().map(|l| l.size[0]).fold(0.0, f32::max) - 2.0 * SIDE;
    let room = |size: [f32; 2]| [size[0] - 2.0 * MARGIN, size[1] - 2.0 * MARGIN - 12.0];
    // On its side when it would be small upright.
    let upright = room(A4)[0] / wide >= 0.58;
    let size = if upright { A4 } else { [A4[1], A4[0]] };
    let [across, tall] = room(size);
    let k = (across / wide).min(LARGEST);
    let pages = lay(&layouts, tall / k);
    let title = match s.sheet.look.title.as_str() {
        "" => s.title(),
        t => t.into(),
    };
    let day = date::iso(now_serial().floor());
    let total = pages.len();
    let place = |x: f32, down: f32| [MARGIN + x * k, size[1] - MARGIN - down * k];
    let pages: Vec<Page> = (pages.into_iter().enumerate())
        .map(|(i, pieces)| {
            let foot = |text: String, x: f32| Word {
                text,
                at: [x, MARGIN - 6.0],
                size: 7.5,
                shown: true,
            };
            let mut page = Page {
                size,
                words: vec![
                    foot(format!("{title}, {day}"), MARGIN),
                    foot(format!("{} / {total}", i + 1), size[0] - MARGIN - 22.0),
                ],
                pictures: Vec::new(),
            };
            for p in pieces {
                let part = &parts[p.part];
                let (pixels, rgb) = part.cut(p.x, p.y);
                if pixels.contains(&0) {
                    continue;
                }
                let high = p.y[1] - p.y[0];
                page.pictures.push(Picture {
                    at: place(0.0, p.down + high),
                    size: [(p.x[1] - p.x[0]) * k, high * k],
                    pixels,
                    rgb,
                });
                let inside = |w: &&crate::grid::Word| w.y > p.y[0] && w.y <= p.y[1];
                page.words
                    .extend(part.layout.words.iter().filter(inside).map(|w| Word {
                        text: w.text.clone(),
                        at: place(w.x - p.x[0], p.down + w.y - p.y[0]),
                        size: w.size * k,
                        shown: false,
                    }));
            }
            page
        })
        .collect();
    crate::files::replace(to, &pdf::write(&title, &pages))
        .map_err(|e| format!("{}: {e}", to.display()))?;
    text::out(&format!("{}\n", to.display()));
    text::note(&format!(
        "{}, {}, {}.",
        count(rows.len(), "row"),
        count(cols.len(), "column"),
        count(total, "page")
    ));
    if k < SMALL {
        text::note("It is so wide that its text is small on paper. Pick columns with --cols.");
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout(above: f32, rows: usize) -> Layout {
        let strip = HEAD_H + 26.0;
        let top = above + strip;
        Layout {
            scale: 2.0,
            size: [700.0, top + rows as f32 * 26.0],
            above,
            strip,
            rows: (0..rows)
                .map(|i| [top + i as f32 * 26.0, top + (i + 1) as f32 * 26.0])
                .collect(),
            words: Vec::new(),
        }
    }

    #[test]
    fn pages_hold_whole_rows_under_their_headings() {
        let high = 1000.0;
        let pages = lay(&[layout(300.0, 40), layout(0.0, 40)], high);
        let mut rows = 0.0;
        for (i, page) in pages.iter().enumerate() {
            // The first page starts with the title, the others with the headings.
            let head = &page[usize::from(i == 0)];
            assert_eq!(head.y[1] - head.y[0], 26.0);
            let mut down = 0.0;
            for p in page {
                assert_eq!(p.down, down);
                down += p.y[1] - p.y[0];
            }
            assert!(down <= high);
            rows += down - 26.0 - if i == 0 { 300.0 } else { 0.0 };
        }
        assert_eq!(rows, 80.0 * 26.0);
    }

    #[test]
    fn a_row_higher_than_a_page_still_gets_one() {
        let mut l = layout(0.0, 1);
        l.rows[0][1] = l.rows[0][0] + 5000.0;
        assert_eq!(lay(&[l], 1000.0).len(), 1);
    }
}
