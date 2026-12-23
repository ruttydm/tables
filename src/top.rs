//! What a table can have above its cells: a title, figures on cards, and charts. A view file or
//! a command puts it there; it scrolls away with the rows.

use rune::{
    Align, Color, Cursor, El, Side, Tx, VectorScene, VectorShape, canvas_vector, el, icon, row,
    text,
};

use crate::app::App;
use crate::engine::locale::{self, Dates};
use crate::engine::look::{Card, Chart, ChartKind, Figure, Plot, Shown};
use crate::engine::{Format, Tint, Value, date, value};
use crate::grid;
use crate::theme::{Theme, font, icons, sized_width};

const EDGE: f32 = 18.0;
const GAP: f32 = 12.0;
const CARD_W: f32 = 168.0;
const CHART_W: f32 = 380.0;
const CHART_H: f32 = 232.0;
/// Inside a card or chart, to each side.
const IN: f32 = 14.0;
/// A line of the note under the title, and how many there may be.
const NOTE_H: f32 = 20.0;
const NOTE_LINES: usize = 3;
/// A line of the note on a card, and how many there may be.
const SAY_H: f32 = 16.0;
const SAY_LINES: usize = 2;
/// The narrowest picture that has room for this.
pub const LEAST: f32 = 640.0;

/// Things of the same kind in rows as wide as the window.
struct Rows {
    across: usize,
    w: f32,
    h: f32,
    count: usize,
}

impl Rows {
    fn of(count: usize, least: f32, most: f32, h: f32, room: f32) -> Self {
        let across = (((room + GAP) / (least + GAP)) as usize).clamp(1, count.max(1));
        // Five in a row of four would leave one alone; three and two look meant.
        let lines = count.div_ceil(across).max(1);
        let across = count.div_ceil(lines).max(1);
        let w = (room - GAP * (across - 1) as f32) / across as f32;
        Self {
            across,
            w: w.min(most).max(40.0),
            h,
            count,
        }
    }

    fn height(&self) -> f32 {
        let lines = self.count.div_ceil(self.across) as f32;
        lines * self.h + (lines - 1.0).max(0.0) * GAP
    }

    /// Where the nth goes.
    fn at(&self, n: usize) -> [f32; 2] {
        [
            (n % self.across) as f32 * (self.w + GAP),
            (n / self.across) as f32 * (self.h + GAP),
        ]
    }
}

fn room(app: &App) -> f32 {
    (app.viewport[2] - 2.0 * EDGE).max(120.0)
}

fn cards(app: &App) -> Rows {
    let all = &app.sheet().look.cards;
    let most = if all.len() < 3 { 320.0 } else { f32::MAX };
    let mut rows = Rows::of(all.len(), CARD_W, most, 64.0, room(app));
    // Every card is as high as the longest note asks for.
    let longest = all.iter().zip(&app.calc.top.cards);
    let longest = longest.map(|(c, shown)| match c.note.is_empty() {
        true => 0,
        false => say(shown, rows.w).len().max(1),
    });
    rows.h = match longest.max().unwrap_or(0) {
        0 => 64.0,
        n => 66.0 + SAY_H * n as f32,
    };
    rows
}

/// The note on a card this wide.
fn say(shown: &Shown, w: f32) -> Vec<String> {
    let note = shown.note.shown(None, false);
    folded(&note, w - 2.0 * IN, 11.5, SAY_LINES)
}

/// Text over as many lines as it needs, up to this many. The last one ends in dots when it
/// doesn't fit.
fn folded(s: &str, w: f32, size: f32, most: usize) -> Vec<String> {
    let mut all = grid::lines(s, w, false, size);
    if all.len() > most {
        let rest = all.split_off(most - 1).join(" ");
        all.push(rest);
    }
    all
}

fn charts(app: &App) -> Rows {
    let n = app.sheet().look.charts.len();
    Rows::of(n, CHART_W, f32::MAX, CHART_H, room(app))
}

/// The note over as many lines as it needs, up to three.
fn note_lines(app: &App) -> Vec<String> {
    folded(&app.sheet().look.note, room(app), 13.0, NOTE_LINES)
}

/// The parts that are there, with how high each is.
fn parts(app: &App) -> [f32; 4] {
    let look = &app.sheet().look;
    let noted = if look.note.is_empty() {
        0
    } else {
        note_lines(app).len()
    };
    let part = |there: bool, h: f32| if there { h } else { 0.0 };
    [
        part(!look.title.is_empty(), 28.0),
        NOTE_H * noted as f32,
        part(!look.cards.is_empty(), GAP + cards(app).height()),
        part(!look.charts.is_empty(), GAP + charts(app).height()),
    ]
}

/// How high all of it is, 0 when there is nothing.
pub fn height(app: &App) -> f32 {
    if !app.sheet().look.has_top() {
        return 0.0;
    }
    (EDGE + parts(app).iter().sum::<f32>() + EDGE).round()
}

pub fn view(app: &App, t: &Theme) -> Option<El> {
    let look = &app.sheet().look;
    if !look.has_top() {
        return None;
    }
    let [title, note, figures, _] = parts(app);
    let line = |s: &str, size: f32, weight: f32, ink: Color, y: f32, h: f32| {
        text(s.to_string())
            .font(font(size, weight))
            .color(ink)
            .align_y(Align::Center)
            .truncate()
            .absolute(EDGE, y)
            .size(room(app), h)
    };
    let mut out = el()
        .key("top")
        .size(app.viewport[2], height(app))
        .fill(t.bg)
        .sticky_left(0.0);
    if title > 0.0 {
        out = out.child(line(&look.title, 20.0, 700.0, t.text, EDGE - 2.0, title));
    }
    if note > 0.0 {
        for (i, s) in note_lines(app).iter().enumerate() {
            let y = EDGE + title + i as f32 * NOTE_H;
            out = out.child(line(s, 13.0, 400.0, t.muted, y, NOTE_H));
        }
    }
    let accent = look.accent.unwrap_or(Tint::Accent);
    let mut y = EDGE + title + note + GAP;
    let spots = cards(app);
    for (i, (c, shown)) in look.cards.iter().zip(&app.calc.top.cards).enumerate() {
        let [cx, cy] = spots.at(i);
        let mut face = card(t, c, shown, spots.w, spots.h)
            .key(format!("card-{i}"))
            .absolute(EDGE + cx, y + cy);
        if let Some(lead) = app.lead_to(&c.link) {
            let to = lead.to;
            face = face
                .role("button")
                .cursor(Cursor::Pointer)
                .hover(t.hover)
                .help(format!("Go to {}", lead.name))
                .child(
                    icon(&icons::GO, 14.0)
                        .color(t.muted)
                        .absolute(spots.w - 24.0, 10.0),
                )
                .on_press(move |s: &mut App, tx: &mut Tx| s.follow(&to, tx));
        }
        out = out.child(face);
    }
    y += figures;
    let spots = charts(app);
    for (i, (c, plot)) in look.charts.iter().zip(&app.calc.top.plots).enumerate() {
        let [cx, cy] = spots.at(i);
        out = out.child(
            chart(t, c, plot, accent, spots.w)
                .key(format!("chart-{i}"))
                .absolute(EDGE + cx, y + cy),
        );
    }
    Some(out)
}

/// The words up there and where they are, for a page that is searched as text.
#[cfg(not(target_arch = "wasm32"))]
pub fn words(app: &App) -> Vec<grid::Word> {
    let look = &app.sheet().look;
    let [title, note, ..] = parts(app);
    let mut out = Vec::new();
    let mut add = |text: String, x: f32, y: f32, size: f32| {
        if !text.is_empty() {
            out.push(grid::Word { text, x, y, size });
        }
    };
    if title > 0.0 {
        add(look.title.clone(), EDGE, EDGE + 19.0, 20.0);
    }
    if note > 0.0 {
        for (i, s) in note_lines(app).into_iter().enumerate() {
            add(s, EDGE, EDGE + title + i as f32 * NOTE_H + 14.0, 13.0);
        }
    }
    let spots = cards(app);
    for (i, (c, shown)) in look.cards.iter().zip(&app.calc.top.cards).enumerate() {
        let [x, y] = spots.at(i);
        let (x, y) = (EDGE + x + IN, EDGE + title + note + GAP + y);
        let value = shown.value.shown(c.decimals, c.percent);
        let size = fitting(&value, 21.0, spots.w - 2.0 * IN);
        add(c.label.clone(), x, y + 22.0, 12.0);
        add(value, x, y + 49.0, size);
        for (i, s) in say(shown, spots.w).into_iter().enumerate() {
            add(s, x, y + 69.0 + i as f32 * SAY_H, 11.5);
        }
    }
    out
}

fn frame(t: &Theme, w: f32, h: f32) -> El {
    el().size(w, h)
        .radius(t.r(10.0))
        .fill(t.header)
        .border(1.0, t.edge)
}

/// The largest size, up to `most`, in which text fits.
fn fitting(s: &str, most: f32, w: f32) -> f32 {
    let long = sized_width(s, true, most);
    if long <= w {
        most
    } else {
        (most * w / long).max(12.0)
    }
}

fn card(t: &Theme, c: &Card, all: &Shown, w: f32, h: f32) -> El {
    let Shown { value, sign, .. } = all;
    let shown = value.shown(c.decimals, c.percent);
    let tint = c.tint(*sign);
    let ink = match (&value.value, tint) {
        (Value::Err(_), _) => t.danger,
        (_, Some(tint)) => t.ink(tint),
        _ => t.text,
    };
    let inner = w - 2.0 * IN;
    let line = |s: String, size: f32, weight: f32, ink: Color, y: f32, h: f32| {
        text(s)
            .font(font(size, weight))
            .color(ink)
            .align_y(Align::Center)
            .truncate()
            .absolute(IN, y)
            .size(inner, h)
    };
    let mut out = frame(t, w, h)
        .label(format!("{}: {shown}", c.label))
        .child(
            // Next to it is the arrow of a card that leads somewhere.
            line(c.label.clone(), 12.0, 500.0, t.muted, 9.0, 18.0).size(
                if c.link.is_empty() {
                    inner
                } else {
                    inner - 14.0
                },
                18.0,
            ),
        )
        .child(line(
            shown.clone(),
            fitting(&shown, 21.0, inner),
            650.0,
            ink,
            28.0,
            28.0,
        ));
    for (i, s) in say(all, w).into_iter().enumerate() {
        let y = 57.0 + i as f32 * SAY_H;
        out = out.child(line(s, 11.5, 400.0, t.muted, y, SAY_H));
    }
    // A card leaves out cents that are there.
    if value.value.number().is_some() {
        let whole = exact(&value.value, value.format);
        if !c.percent && whole != shown {
            out = tip(out, &c.label, [whole]);
        }
    }
    if let Some(tint) = tint {
        out = out.fill(t.bg.mix(t.fill(tint), 0.6));
    }
    out
}

/// Says what is under the pointer, at once: a name, and a line for each value.
fn tip(e: El, name: &str, lines: impl IntoIterator<Item = String>) -> El {
    let mut lines = lines.into_iter();
    let e = if name.trim().is_empty() {
        e.help(lines.next().unwrap_or_default())
    } else {
        e.help(name)
    };
    lines
        .fold(e, |e, line| e.help_row(line))
        .help_delay(0.0)
        .help_side(Side::Top)
}

/// A number with nothing left out.
fn exact(v: &Value, format: Format) -> String {
    let format = match format {
        Format::Auto if v.currency().is_some() => Format::Currency,
        Format::Auto => Format::Number,
        f => f,
    };
    value::display(v, format, None)
}

/// A chart's number with nothing left out.
fn full(n: f64, like: &Figure) -> String {
    exact(&Value::amount(n, like.value.currency()), like.format)
}

/// A number short enough for the side of a chart.
fn short(n: f64, like: &Figure) -> String {
    if matches!(like.format, Format::Date | Format::DateTime) {
        return value::display(&Value::Num(n), Format::Date, None);
    }
    let (scale, unit) = match n.abs() {
        a if like.format == Format::Percent || a < 10_000.0 => (1.0, ""),
        a if a < 1_000_000.0 => (1e3, "k"),
        _ => (1e6, "M"),
    };
    let n = n / scale;
    let decimals = match () {
        () if like.format == Format::Percent => {
            u8::from(n.abs() < 0.0995 && (n * 1e3).round() % 10.0 != 0.0)
        }
        () if n.abs() < 0.0995 && (n * 1e3).round() % 10.0 != 0.0 => 3,
        () if n != 0.0 && n.abs() < 0.995 && like.value.currency().is_some() => 2,
        () if n.abs() < 0.995 && (n * 100.0).round() % 10.0 != 0.0 => 2,
        () if unit == "M" || (n.abs() < 9.95 && (n * 10.0).round() % 10.0 != 0.0) => 1,
        () => 0,
    };
    let v = Value::amount(n, like.value.currency());
    let format = match like.format {
        Format::Percent => Format::Percent,
        _ if like.value.currency().is_some() => Format::Currency,
        _ => Format::Number,
    };
    value::display(&v, format, Some(decimals)) + unit
}

/// The numbers beside a chart, with the decimals it takes to tell them apart.
fn marks(ticks: &[f64], like: &Figure) -> Vec<String> {
    let mut out: Vec<String> = ticks.iter().map(|n| short(*n, like)).collect();
    let format = match like.value.currency() {
        Some(_) => Format::Currency,
        None if like.format == Format::Percent => Format::Percent,
        None => Format::Number,
    };
    for decimals in 1..5 {
        if out.windows(2).all(|w| w[0] != w[1]) {
            break;
        }
        out = (ticks.iter())
            .map(|n| {
                let v = Value::amount(*n, like.value.currency());
                value::display(&v, format, Some(decimals))
            })
            .collect();
    }
    out
}

/// Whether two colours are easily told from each other.
fn apart(a: Color, b: Color) -> bool {
    let (a, b) = (a.to_oklab(), b.to_oklab());
    let far: f32 = (0..3).map(|i| (a[i] - b[i]).powi(2)).sum();
    far.sqrt() > 0.09
}

/// Colours for things side by side, the table's own first and none that looks like it.
pub fn cycle(t: &Theme, accent: Tint, i: usize) -> Tint {
    const REST: [Tint; 8] = [
        Tint::Blue,
        Tint::Orange,
        Tint::Teal,
        Tint::Purple,
        Tint::Yellow,
        Tint::Pink,
        Tint::Gray,
        Tint::Red,
    ];
    let all: Vec<Tint> = [accent]
        .into_iter()
        .chain(
            REST.into_iter()
                .filter(|c| apart(t.mark(*c), t.mark(accent))),
        )
        .collect();
    all[i % all.len()]
}

fn chart(t: &Theme, c: &Chart, plot: &Plot, accent: Tint, w: f32) -> El {
    let tint = |i: usize| (c.colors.get(i).copied()).unwrap_or_else(|| cycle(t, accent, i));
    let inner = w - 2.0 * IN;
    let mut out = frame(t, w, CHART_H).label(format!("Chart: {}", c.title));
    let mut head = row()
        .absolute(IN, 9.0)
        .size(inner, 20.0)
        .items_center()
        .gap(12.0)
        .child(
            text(c.title.clone())
                .font(font(13.0, 600.0))
                .color(t.text)
                .truncate()
                .grow(1.0)
                .min_w(0.0),
        );
    let many = matches!(
        c.kind,
        ChartKind::Bars | ChartKind::Columns | ChartKind::Line
    ) && plot.values.len() > 1;
    if many {
        for i in 0..plot.values.len() {
            let name = c.names.get(i).or(c.values.get(i)).cloned();
            head = head.child(
                row()
                    .gap(5.0)
                    .items_center()
                    .child(el().size(8.0, 8.0).radius(t.r(2.0)).fill(t.mark(tint(i))))
                    .child(
                        text(name.unwrap_or_default())
                            .font(font(11.0, 400.0))
                            .color(t.muted),
                    ),
            );
        }
    }
    out = out.child(head);
    let empty = plot.is_empty();
    let below = plot.values.iter().flatten().any(|n| *n < 0.0);
    let trouble = match &plot.error {
        Some(e) => Some(e.clone()),
        None if empty => Some("Nothing to draw yet.".into()),
        None if below && c.kind == ChartKind::Donut => {
            Some("Parts of a whole can’t be below zero. Try bars.".into())
        }
        None => None,
    };
    let body = el().absolute(IN, 38.0).size(inner, CHART_H - 38.0 - IN);
    let size = [inner, CHART_H - 38.0 - IN];
    out.child(match trouble {
        Some(e) => body.center().child(
            row()
                .gap(6.0)
                .items_center()
                .child(icon(&icons::WARN, 14.0).color(t.faint))
                .child(text(e).font(font(12.0, 400.0)).color(t.muted)),
        ),
        None => body.children(match c.kind {
            ChartKind::Bars if many => pairs(t, plot, size, &tint),
            ChartKind::Bars => bars(t, plot, size, &c.colors, accent),
            ChartKind::Donut => donut(t, plot, size, c.colors.len(), &tint),
            ChartKind::Columns | ChartKind::Line => upright(t, c, plot, size, &tint),
            ChartKind::Scatter => scatter(t, c, plot, size, &tint),
        }),
    })
}

fn label(t: &Theme, s: String, x: f32, y: f32, w: f32, h: f32, align: Align) -> El {
    text(s)
        .font(font(11.0, 400.0))
        .color(t.muted)
        .align(align)
        .align_y(Align::Center)
        .truncate()
        .absolute(x, y)
        .size(w, h)
}

fn bars(t: &Theme, plot: &Plot, [w, h]: [f32; 2], colors: &[Tint], accent: Tint) -> Vec<El> {
    let (Some(values), Some(like)) = (plot.values.first(), plot.like.first()) else {
        return Vec::new();
    };
    let all: Vec<(&str, f64)> = (plot.labels.iter().map(String::as_str))
        .zip(values.iter().copied())
        .filter(|(l, n)| !l.is_empty() || *n != 0.0)
        .collect();
    let fits = (h / 17.0) as usize;
    let shown = if all.len() > fits {
        fits - 1
    } else {
        all.len()
    };
    let step = (h / (shown + usize::from(all.len() > fits)).max(1) as f32).min(34.0);
    let top = (h - step * (shown + usize::from(all.len() > fits)) as f32) / 2.0;
    let wide = |s: &str| sized_width(s, false, 11.0) + 4.0;
    let names = (all.iter().take(shown))
        .map(|(l, _)| wide(l))
        .fold(0.0, f32::max)
        .min(w * 0.36);
    let numbers = (all.iter().take(shown))
        .map(|(_, n)| wide(&short(*n, like)))
        .fold(0.0, f32::max);
    let left = names + 8.0;
    let room = w - left - numbers - 6.0;
    let lo = all.iter().map(|(_, n)| *n).fold(0.0, f64::min);
    let hi = all.iter().map(|(_, n)| *n).fold(0.0, f64::max);
    // Bars below zero go left from a line that moves right to give them room, with their number
    // on the same side as every other.
    let per = room / (hi - lo) as f32;
    let zero = left - lo as f32 * per;
    let mut out = Vec::new();
    for (i, (name, n)) in all.iter().take(shown).enumerate() {
        let y = top + i as f32 * step;
        let thick = (step - 7.0).clamp(8.0, 18.0);
        let long = (n.abs() as f32 * per).max(1.5);
        let tint = match colors {
            [] if *n < 0.0 => Tint::Red,
            [] => accent,
            [one] => *one,
            many => many[i % many.len()],
        };
        let x = if *n < 0.0 { zero - long } else { zero };
        out.push(label(t, (*name).into(), 0.0, y, names, step, Align::End));
        out.push(
            el().absolute(x, y + (step - thick) / 2.0)
                .size(long, thick)
                .radius(t.r(3.0))
                .fill(t.mark(tint)),
        );
        let end = if *n < 0.0 { zero } else { x + long };
        let number = label(
            t,
            short(*n, like),
            end + 6.0,
            y,
            numbers,
            step,
            Align::Start,
        );
        out.push(number.color(t.text));
        let over = el().key(format!("bar-{i}")).absolute(0.0, y).size(w, step);
        out.push(tip(
            over.radius(t.r(4.0)).hover(t.hover),
            name,
            [full(*n, like)],
        ));
    }
    if shown < all.len() {
        let more = format!("and {} more", all.len() - shown);
        let y = top + shown as f32 * step;
        out.push(label(t, more, left, y, w - left, step, Align::Start));
    }
    if lo < 0.0 {
        out.push(
            el().absolute(zero, top)
                .size(1.0, shown as f32 * step)
                .fill(t.edge),
        );
    }
    out
}

/// Bars for several numbers behind each label: one thin bar for each, under one another.
fn pairs(t: &Theme, plot: &Plot, [w, h]: [f32; 2], tint: &dyn Fn(usize) -> Tint) -> Vec<El> {
    if plot.like.is_empty() {
        return Vec::new();
    }
    let n = plot.values.len();
    let at = |s: usize, i: usize| plot.values[s].get(i).copied().unwrap_or(0.0);
    let like = |s: usize| &plot.like[s.min(plot.like.len() - 1)];
    let all: Vec<usize> = (0..plot.labels.len())
        .filter(|&i| !plot.labels[i].is_empty() || (0..n).any(|s| at(s, i) != 0.0))
        .collect();
    let fits = (h / (n as f32 * 12.0 + 5.0)).max(2.0) as usize;
    let cut = all.len() > fits;
    let shown = if cut { fits - 1 } else { all.len() };
    let rest = if cut { 17.0 } else { 0.0 };
    let step = ((h - rest) / shown.max(1) as f32).min(n as f32 * 16.0 + 8.0);
    let top = (h - rest - step * shown as f32) / 2.0;
    let wide = |s: &str| sized_width(s, false, 11.0) + 4.0;
    let some = &all[..shown];
    let names = (some.iter().map(|&i| wide(&plot.labels[i])))
        .fold(0.0, f32::max)
        .min(w * 0.36);
    let each = || (some.iter()).flat_map(|&i| (0..n).map(move |s| (s, i)));
    let numbers = (each().map(|(s, i)| wide(&short(at(s, i), like(s))))).fold(0.0, f32::max);
    let left = names + 8.0;
    let lo = each().map(|(s, i)| at(s, i)).fold(0.0, f64::min);
    let hi = each().map(|(s, i)| at(s, i)).fold(0.0, f64::max);
    let per = (w - left - numbers - 6.0) / (hi - lo).max(f64::MIN_POSITIVE) as f32;
    let zero = left - lo as f32 * per;
    let line = (step - 5.0) / n as f32;
    let mut out = Vec::new();
    for (k, &i) in some.iter().enumerate() {
        let y = top + k as f32 * step;
        let name = &plot.labels[i];
        out.push(label(t, name.clone(), 0.0, y, names, step, Align::End));
        for s in 0..n {
            let v = at(s, i);
            let long = (v.abs() as f32 * per).max(1.5);
            let x = if v < 0.0 { zero - long } else { zero };
            let y = y + 2.5 + s as f32 * line;
            out.push(
                el().absolute(x, y + 1.0)
                    .size(long, line - 2.0)
                    .radius(t.r(2.0))
                    .fill(t.mark(tint(s))),
            );
            let end = if v < 0.0 { zero } else { x + long };
            let said = short(v, like(s));
            let number = label(t, said, end + 6.0, y, numbers, line, Align::Start);
            out.push(number.color(t.text));
        }
        let over = el().key(format!("bar-{k}")).absolute(0.0, y).size(w, step);
        let said: Vec<String> = (0..n).map(|s| full(at(s, i), like(s))).collect();
        out.push(tip(over.radius(t.r(4.0)).hover(t.hover), name, said));
    }
    if cut {
        let more = format!("and {} more", all.len() - shown);
        let y = top + shown as f32 * step;
        out.push(label(t, more, left, y, w - left, rest, Align::Start));
    }
    out
}

/// Round steps that cover `lo` to `hi` in about `n` parts.
fn steps(lo: f64, hi: f64, n: f64) -> Vec<f64> {
    let rough = (hi - lo).max(f64::MIN_POSITIVE) / n;
    let ten = 10f64.powf(rough.log10().floor());
    let step = [1.0, 2.0, 2.5, 5.0, 10.0]
        .into_iter()
        .map(|s| s * ten)
        .find(|s| *s >= rough)
        .unwrap_or(10.0 * ten);
    let first = (lo / step).floor() as i64;
    let last = (hi / step).ceil() as i64;
    (first..=last).map(|i| i as f64 * step).collect()
}

/// Round days between two dates, at most `room` of them, each with a short name.
fn moments(lo: f64, hi: f64, room: usize) -> Vec<(f64, String)> {
    let named = |days: Vec<f64>, pat: &str| -> Vec<(f64, String)> {
        let name = |n: f64| date::pattern(n, pat).unwrap_or_default();
        days.into_iter().map(|n| (n, name(n))).collect()
    };
    let (Some((y0, m0, _)), Some((y1, m1, _))) = (date::civil(lo), date::civil(hi)) else {
        return Vec::new();
    };
    let first = |month: i64| date::serial(month.div_euclid(12), month.rem_euclid(12) + 1, 1);
    let (from, to) = (y0 * 12 + m0 - 1, y1 * 12 + m1 - 1);
    let inside = |n: &f64| (lo.floor()..=hi).contains(n);
    if hi - lo < 62.0 {
        let pat = match locale::current().dates {
            Dates::MonthFirst | Dates::SlashesMonthFirst => "mmm d",
            _ => "d mmm",
        };
        for step in [1, 2, 7, 14, 28] {
            let last = (hi - lo.floor()) as i64 / step;
            if last < room as i64 {
                let days = (0..=last).map(|i| lo.floor() + (i * step) as f64);
                return named(days.collect(), pat);
            }
        }
    }
    for step in [1, 2, 3, 6, 12, 24, 60, 120, 240, 600] {
        let months = from.div_euclid(step)..=to.div_euclid(step);
        let days: Vec<f64> = months.map(|i| first(i * step)).filter(inside).collect();
        if days.len() <= room {
            return named(days, if step < 12 { "mmm yy" } else { "yyyy" });
        }
    }
    Vec::new()
}

/// Standing bars, or lines.
fn upright(
    t: &Theme,
    c: &Chart,
    plot: &Plot,
    [w, h]: [f32; 2],
    tint: &dyn Fn(usize) -> Tint,
) -> Vec<El> {
    const FOOT: f32 = 20.0;
    let lines = c.kind == ChartKind::Line;
    let count = plot
        .labels
        .len()
        .min(plot.values.iter().map(Vec::len).max().unwrap_or(0));
    let like = plot.like.first().cloned().unwrap_or_default();
    let seen = || {
        plot.values
            .iter()
            .flat_map(|v| v.iter().take(count))
            .copied()
    };
    let (mut lo, hi) = (seen().fold(f64::MAX, f64::min), seen().fold(0.0, f64::max));
    // A line may start above zero when what matters is how it moves; a bar's length is the point.
    if !lines || lo < 0.0 || lo < hi * 0.5 {
        lo = lo.min(0.0);
    }
    let ticks = steps(lo, hi, 4.0);
    let (lo, hi) = (ticks[0], ticks[ticks.len() - 1]);
    let tall = h - FOOT;
    let y = |n: f64| 6.0 + ((hi - n) / (hi - lo)) as f32 * (tall - 6.0);
    let texts = marks(&ticks, &like);
    let side = (texts.iter())
        .map(|s| sized_width(s, false, 11.0))
        .fold(0.0, f32::max)
        + 10.0;
    let mut out = Vec::new();
    for (n, s) in ticks.iter().zip(texts) {
        let faint = if *n == 0.0 { t.edge } else { t.line };
        out.push(el().absolute(side, y(*n)).size(w - side, 1.0).fill(faint));
        out.push(label(t, s, 0.0, y(*n) - 8.0, side - 8.0, 16.0, Align::End));
    }
    let slot = (w - side) / count.max(1) as f32;
    // Dates sit where they fall in time; anything else is evenly apart.
    let far = plot.at.first().zip(plot.at.last()).filter(|(a, b)| b > a);
    let middle = |i: usize| match far {
        Some((a, b)) if lines => {
            side + 6.0 + ((plot.at[i] - a) / (b - a)) as f32 * (w - side - 14.0)
        }
        _ => side + (i as f32 + 0.5) * slot,
    };
    if lines {
        let mut scene = VectorScene::new(w, h);
        for (k, values) in plot.values.iter().enumerate() {
            let points: Vec<[f32; 2]> = (values.iter().take(count).enumerate())
                .filter(|(_, n)| n.is_finite())
                .map(|(i, n)| [middle(i), y(*n)])
                .collect();
            let path = path(&points);
            let ink = t.mark(tint(k));
            // Shading down to anything but zero would make small differences look large.
            if let (1, true, Some(a), Some(b)) =
                (plot.values.len(), lo <= 0.0, points.first(), points.last())
            {
                let foot = y(0.0);
                let under = format!("{path} L {} {foot} L {} {foot} Z", b[0], a[0]);
                scene = scene.shape(VectorShape::svg(&under).fill_color(ink.alpha(0.14)));
            }
            scene = scene.shape(VectorShape::svg(&path).stroke_color(ink, 2.0));
            if let Some(p) = points.last() {
                scene = scene.shape(VectorShape::circle(*p, 3.5).fill_color(ink));
            }
        }
        out.push(canvas_vector(&scene, 0.0).absolute(0.0, 0.0).size(w, h));
    } else {
        let sets = plot.values.len() as f32;
        let thick = ((slot * 0.72 - (sets - 1.0) * 2.0) / sets).clamp(1.5, 34.0);
        let all = sets * thick + (sets - 1.0) * 2.0;
        for (k, values) in plot.values.iter().enumerate() {
            for (i, n) in values
                .iter()
                .take(count)
                .enumerate()
                .filter(|(_, n)| **n != 0.0)
            {
                let x = middle(i) - all / 2.0 + k as f32 * (thick + 2.0);
                let (a, b) = (y(n.max(0.0)), y(n.min(0.0)));
                let face = if *n < 0.0 && plot.values.len() == 1 {
                    Tint::Red
                } else {
                    tint(k)
                };
                out.push(
                    el().absolute(x, a)
                        .size(thick, (b - a).max(1.5))
                        .radius(t.r((thick / 4.0).min(3.0)))
                        .fill(t.mark(face)),
                );
            }
        }
    }
    // As many names as there is room for; along time, on round days.
    let along = far.filter(|_| lines).map(|(a, b)| {
        let room = ((w - side) / 64.0) as usize;
        let place = |n: f64| side + 6.0 + ((n - a) / (b - a)) as f32 * (w - side - 14.0);
        (moments(*a, *b, room).into_iter())
            .map(|(n, name)| (place(n), name))
            .collect::<Vec<_>>()
    });
    let names = along.unwrap_or_else(|| {
        let names = plot.labels.iter().take(count).enumerate();
        names.map(|(i, l)| (middle(i), l.clone())).collect()
    });
    let widest = (names.iter())
        .map(|(_, l)| sized_width(l, false, 11.0))
        .fold(0.0, f32::max)
        .min(110.0)
        + 10.0;
    let mut free = 0.0;
    for (at, name) in names {
        let x = (at - widest / 2.0).clamp(0.0, w - widest);
        if x >= free {
            free = x + widest;
            let y = tall + 3.0;
            out.push(label(t, name, x, y, widest, 16.0, Align::Center));
        }
    }
    // Every place says its numbers, as far as the pointer can tell them apart.
    let every = count.div_ceil(((w - side) / 3.0) as usize).max(1);
    let spots: Vec<usize> = (0..count).step_by(every).collect();
    for (k, i) in spots.iter().copied().enumerate() {
        let at = middle(i);
        let from = match k.checked_sub(1) {
            Some(k) => f32::midpoint(middle(spots[k]), at),
            None => side,
        };
        let to = spots
            .get(k + 1)
            .map_or(w, |n| f32::midpoint(at, middle(*n)));
        let mut over = el()
            .key(format!("at-{i}"))
            .absolute(from, 0.0)
            .size((to - from).max(1.0), tall)
            .hover_group();
        if lines {
            let rule = el().absolute(at - from, 0.0).size(1.0, tall).fill(t.edge);
            over = over.child(rule.group_opacity(0.0, 1.0));
            for (k, values) in plot.values.iter().enumerate() {
                let Some(n) = values.get(i).filter(|n| n.is_finite()) else {
                    continue;
                };
                over = over.child(
                    el().absolute(at - from - 3.5, y(*n) - 3.5)
                        .size(7.0, 7.0)
                        .radius(3.5)
                        .fill(t.mark(tint(k)))
                        .group_opacity(0.0, 1.0),
                );
            }
        } else {
            over = over.radius(t.r(4.0)).hover(t.hover);
        }
        let many = plot.values.len() > 1;
        let all = plot.values.iter().enumerate().filter_map(|(k, values)| {
            let n = values.get(i).filter(|n| n.is_finite())?;
            let n = full(*n, plot.like.get(k).unwrap_or(&like));
            Some(if many {
                format!("{}: {n}", series(c, k))
            } else {
                n
            })
        });
        out.push(tip(over, &plot.labels[i], all));
    }
    out
}

/// What one of a chart's values is called.
fn series(c: &Chart, k: usize) -> &str {
    c.names.get(k).or(c.values.get(k)).map_or("", |s| s)
}

/// A dot for each row, to see how one number goes with another.
fn scatter(
    t: &Theme,
    c: &Chart,
    plot: &Plot,
    [w, h]: [f32; 2],
    tint: &dyn Fn(usize) -> Tint,
) -> Vec<El> {
    /// The most dots that say what they are.
    const MOST: usize = 600;
    const R: f32 = 4.5;
    let ([xs, ys], [like_x, like_y]) = (&plot.values[..], &plot.like[..]) else {
        return Vec::new();
    };
    let dots: Vec<(usize, f64, f64)> = (xs.iter().zip(ys).enumerate())
        .map(|(i, (x, y))| (i, *x, *y))
        .filter(|(_, x, y)| x.is_finite() && y.is_finite())
        .collect();
    let ticks = |all: &mut dyn Iterator<Item = f64>, n: f64| {
        let (lo, hi) = all.fold((f64::MAX, f64::MIN), |(lo, hi), n| (lo.min(n), hi.max(n)));
        // A single value still needs an axis.
        let room = if lo < hi { 0.0 } else { lo.abs() * 0.1 + 1.0 };
        steps(lo - room, hi + room, n)
    };
    if dots.is_empty() {
        return Vec::new();
    }
    let across = ticks(&mut dots.iter().map(|d| d.1), 5.0);
    let up = ticks(&mut dots.iter().map(|d| d.2), 4.0);
    // The names of the two axes: one over the numbers on the left, one under those below.
    let (head, foot) = (16.0, 34.0);
    let tall = h - foot;
    let side = (up.iter())
        .map(|n| sized_width(&short(*n, like_y), false, 11.0))
        .fold(0.0, f32::max)
        + 10.0;
    let right = w - 16.0;
    let part = |n: f64, all: &[f64]| {
        let (lo, hi) = (all[0], all[all.len() - 1]);
        ((n - lo) / (hi - lo)) as f32
    };
    let x = |n: f64| side + part(n, &across) * (right - side);
    let y = |n: f64| tall - part(n, &up) * (tall - head - 4.0);
    let mut out = Vec::new();
    for n in &up {
        out.push(
            el().absolute(side, y(*n))
                .size(right - side, 1.0)
                .fill(t.line),
        );
        let s = short(*n, like_y);
        out.push(label(t, s, 0.0, y(*n) - 8.0, side - 8.0, 16.0, Align::End));
    }
    let wide = (across.iter())
        .map(|n| sized_width(&short(*n, like_x), false, 11.0))
        .fold(0.0, f32::max)
        + 8.0;
    let mut free = f32::MIN;
    for n in &across {
        out.push(
            el().absolute(x(*n), head + 4.0)
                .size(1.0, tall - head - 4.0)
                .fill(t.line),
        );
        let left = (x(*n) - wide / 2.0).min(w - wide);
        if left >= free {
            free = left + wide;
            let s = short(*n, like_x);
            out.push(label(t, s, left, tall + 3.0, wide, 16.0, Align::Center));
        }
    }
    let (name_x, name_y) = (series(c, 0), series(c, 1));
    out.push(label(t, name_y.into(), 0.0, -2.0, w, 14.0, Align::Start));
    out.push(label(
        t,
        name_x.into(),
        side,
        h - 15.0,
        right - side,
        15.0,
        Align::End,
    ));
    let ink = t.mark(tint(0));
    let mut scene = VectorScene::new(w, h);
    for (_, a, b) in &dots {
        scene = scene.shape(
            VectorShape::circle([x(*a), y(*b)], R)
                .fill_color(ink.alpha(0.72))
                .stroke_color(t.header, 1.0),
        );
    }
    out.push(canvas_vector(&scene, 0.0).absolute(0.0, 0.0).size(w, h));
    for (i, a, b) in dots.into_iter().take(MOST) {
        let over = el()
            .key(format!("dot-{i}"))
            .absolute(x(a) - R - 2.0, y(b) - R - 2.0)
            .size(2.0 * R + 4.0, 2.0 * R + 4.0)
            .radius(R + 2.0)
            .hover(ink.alpha(0.5));
        let name = plot.labels.get(i).map_or("", |s| s);
        let lines = [
            format!("{name_x}: {}", full(a, like_x)),
            format!("{name_y}: {}", full(b, like_y)),
        ];
        out.push(tip(over, name, lines));
    }
    out
}

fn path(points: &[[f32; 2]]) -> String {
    (points.iter().enumerate())
        .map(|(i, [x, y])| format!("{} {x:.2} {y:.2}", if i == 0 { "M" } else { "L" }))
        .collect::<Vec<_>>()
        .join(" ")
}

/// `chosen` is how many parts have a colour of their own.
fn donut(
    t: &Theme,
    plot: &Plot,
    [w, h]: [f32; 2],
    chosen: usize,
    tint: &dyn Fn(usize) -> Tint,
) -> Vec<El> {
    let (Some(values), Some(like)) = (plot.values.first(), plot.like.first()) else {
        return Vec::new();
    };
    let mut parts: Vec<(String, f64)> = (plot.labels.iter().cloned())
        .zip(values.iter().copied())
        .collect();
    // The largest comes first. A part keeps the colour given to it where it stood, and colours
    // nobody chose go round in the order drawn.
    let mut order: Vec<usize> = (0..parts.len()).filter(|i| parts[*i].1 > 0.0).collect();
    order.sort_by(|a, b| parts[*b].1.total_cmp(&parts[*a].1));
    parts = order.iter().map(|i| parts[*i].clone()).collect();
    const MOST: usize = 8;
    if parts.len() > MOST {
        let rest = parts.split_off(MOST - 1);
        let n = rest.len();
        parts.push((format!("{n} others"), rest.iter().map(|p| p.1).sum()));
        order.truncate(MOST - 1);
    }
    let tint = |i: usize| match order.get(i) {
        Some(from) if *from < chosen => tint(*from),
        _ => tint(i),
    };
    let total: f64 = parts.iter().map(|p| p.1).sum();
    let (r, hole) = (h / 2.0 - 2.0, h / 2.0 * 0.62);
    let (cx, cy) = (r + 2.0, h / 2.0);
    let on = |angle: f64, r: f32| {
        let a = angle * std::f64::consts::TAU;
        (cx + r * a.sin() as f32, cy - r * a.cos() as f32)
    };
    let mut scene = VectorScene::new(w, h);
    let mut from = 0.0;
    for (i, (_, n)) in parts.iter().enumerate() {
        // A whole circle has no beginning and end for an arc to join.
        let part = (n / total).min(0.9999);
        let to = from + part;
        let big = i32::from(part > 0.5);
        let ((ax, ay), (bx, by)) = (on(from, r), on(to, r));
        let ((cx, cy), (dx, dy)) = (on(to, hole), on(from, hole));
        let d = format!(
            "M {ax} {ay} A {r} {r} 0 {big} 1 {bx} {by} L {cx} {cy} A {hole} {hole} 0 {big} 0 {dx} {dy} Z"
        );
        let shape = VectorShape::svg(&d).fill_color(t.mark(tint(i)));
        scene = scene.shape(if parts.len() > 1 {
            shape.stroke_color(t.header, 1.5)
        } else {
            shape
        });
        from = to;
    }
    let whole = Figure {
        value: Value::amount(total, like.value.currency()),
        format: like.format,
    };
    let whole = short(total, &whole);
    let size = fitting(&whole, 18.0, hole * 1.6);
    let mut out = vec![
        canvas_vector(&scene, 0.0).absolute(0.0, 0.0).size(w, h),
        text(whole)
            .font(font(size, 650.0))
            .color(t.text)
            .align(Align::Center)
            .align_y(Align::Center)
            .absolute(cx - hole, cy - 14.0)
            .size(2.0 * hole, 28.0),
    ];
    let x = 2.0 * r + 24.0;
    let step = (h / parts.len() as f32).min(24.0);
    let top = (h - step * parts.len() as f32) / 2.0;
    let numbers = (parts.iter())
        .map(|(_, n)| sized_width(&short(*n, like), false, 11.0))
        .fold(0.0, f32::max)
        + 4.0;
    for (i, (name, n)) in parts.iter().enumerate() {
        let y = top + i as f32 * step;
        let share = value::display(&Value::Num(n / total), Format::Percent, Some(0));
        let names = (w - x - 16.0 - numbers - 40.0).max(0.0);
        out.push(
            el().absolute(x, y + step / 2.0 - 4.5)
                .size(9.0, 9.0)
                .radius(t.r(2.5))
                .fill(t.mark(tint(i))),
        );
        let name = label(t, name.clone(), x + 16.0, y, names, step, Align::Start);
        out.push(name.color(t.text));
        out.push(label(
            t,
            short(*n, like),
            w - 38.0 - numbers,
            y,
            numbers,
            step,
            Align::End,
        ));
        out.push(label(t, share, w - 34.0, y, 34.0, step, Align::End));
        let over = el()
            .key(format!("part-{i}"))
            .absolute(x - 5.0, y)
            .size(w - x + 5.0, step);
        out.push(tip(
            over.radius(t.r(4.0)).hover(t.hover),
            &parts[i].0,
            [full(*n, like)],
        ));
    }
    // The ring itself speaks too, in strips that each lie in one part of it.
    const STRIP: f32 = 6.0;
    let part = |px: f32, py: f32| {
        let (dx, dy) = (px - cx, py - cy);
        let far = dx.hypot(dy);
        if far < hole || far > r {
            return None;
        }
        let turn = f64::from(dx.atan2(-dy)) / std::f64::consts::TAU;
        let mut left = turn.rem_euclid(1.0) * total;
        parts.iter().position(|(_, n)| {
            left -= n;
            left <= 0.0
        })
    };
    for line in 0..(h / STRIP) as usize {
        let y = line as f32 * STRIP;
        let mut from: Option<(usize, f32)> = None;
        let mut px = cx - r;
        while px <= cx + r + 3.0 {
            let now = part(px + 1.5, y + STRIP / 2.0);
            if from.map(|f| f.0) != now {
                if let Some((i, start)) = from {
                    let (name, n) = &parts[i];
                    let over = el()
                        .key(format!("ring-{line}-{start}"))
                        .absolute(start, y)
                        .size(px - start, STRIP);
                    out.push(tip(over, name, [full(*n, like)]).help_anchor(format!("part-{i}")));
                }
                from = now.map(|i| (i, px));
            }
            px += 3.0;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::date::parse;
    use super::{moments, pairs, short, steps};
    use crate::engine::look::{Figure, Plot};
    use crate::engine::money::Cur;
    use crate::engine::{Tint, Value};
    use crate::theme::theme;

    #[test]
    fn steps_are_round_and_cover_everything() {
        assert_eq!(steps(0.0, 20035.0, 4.0), [0.0, 10000.0, 20000.0, 30000.0]);
        assert_eq!(steps(-3.0, 7.0, 4.0), [-5.0, -2.5, 0.0, 2.5, 5.0, 7.5]);
    }

    #[test]
    fn bars_draw_every_series() {
        let plot = Plot {
            labels: ["Food", "Rent", "Fun"].map(String::from).to_vec(),
            values: vec![vec![5.0, 9.0, 2.0], vec![4.0, 9.0, 3.0]],
            like: vec![Figure::default(); 2],
            ..Plot::default()
        };
        let tint = |i: usize| [Tint::Blue, Tint::Orange][i];
        // For each label its name and what to point at, and a bar and a number for each series.
        let drawn = pairs(&theme(true), &plot, [360.0, 160.0], &tint);
        assert_eq!(drawn.len(), 3 * (2 + 2 * 2));
    }

    #[test]
    fn small_prices_keep_what_tells_them_apart() {
        let like = |cur: Option<&str>| Figure {
            value: Value::amount(0.0, cur.and_then(Cur::new)),
            ..Figure::default()
        };
        let said = |n: f64| short(n, &like(Some("USD")));
        assert_eq!(said(0.018), "$0.018");
        assert_eq!(said(0.1), "$0.10");
        assert_eq!(said(0.36), "$0.36");
        assert_eq!(said(12_300.0), "$12k");
        assert_eq!(short(0.5, &like(None)), "0.5");
    }

    #[test]
    fn time_is_marked_on_round_days_with_room_between() {
        let names = |a: &str, b: &str, room: usize| -> Vec<String> {
            let days = moments(parse(a).unwrap(), parse(b).unwrap(), room);
            days.into_iter().map(|(_, name)| name).collect()
        };
        let year = names("2026-01-28", "2026-12-22", 6);
        assert_eq!(year, ["Mar 26", "May 26", "Jul 26", "Sep 26", "Nov 26"]);
        assert_eq!(names("2026-12-22", "2026-12-23", 9), ["Dec 22", "Dec 23"]);
        let weeks = names("2026-12-01", "2026-12-30", 6);
        assert_eq!(weeks, ["Dec 1", "Dec 8", "Dec 15", "Dec 22", "Dec 29"]);
        assert_eq!(
            names("2019-05-01", "2026-12-30", 4),
            ["2020", "2022", "2024", "2026"]
        );
    }
}
