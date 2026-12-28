//! A table as an Excel workbook: its cells on one sheet, with the formulas Excel knows too, and
//! what the view puts above them on another.

use std::path::Path;

use rust_xlsxwriter::{
    Chart, ChartFont, ChartFormat, ChartLine, ChartMarker, ChartMarkerType, ChartPoint,
    ChartSolidFill, ChartType, Color, DataValidation, Format as Look, FormatAlign, FormatBorder,
    Formula, Workbook, Worksheet, XlsxError,
};

use super::source::Source;
use crate::engine::look::{ChartKind, Figure, Line};
use crate::engine::parse::{Tok, tokenize};
use crate::engine::{Cur, Format, HAlign, Pos, Rect, Tint, Value};
use crate::theme::{Theme, theme};

/// Functions that mean the same in Excel. Others are written as their results.
const SHARED: &[&str] = &[
    "ABS",
    "AND",
    "AVERAGE",
    "AVERAGEIF",
    "AVERAGEIFS",
    "CONCATENATE",
    "COUNT",
    "COUNTA",
    "COUNTBLANK",
    "COUNTIF",
    "COUNTIFS",
    "DATE",
    "DAY",
    "EDATE",
    "EOMONTH",
    "EXP",
    "FV",
    "HLOOKUP",
    "IF",
    "IFERROR",
    "INDEX",
    "INT",
    "IPMT",
    "IRR",
    "ISBLANK",
    "ISNUMBER",
    "ISTEXT",
    "LARGE",
    "LEFT",
    "LEN",
    "LN",
    "LOWER",
    "MATCH",
    "MAX",
    "MEDIAN",
    "MID",
    "MIN",
    "MOD",
    "MONTH",
    "NOT",
    "NOW",
    "NPER",
    "NPV",
    "OR",
    "PI",
    "PMT",
    "POWER",
    "PPMT",
    "PRODUCT",
    "PV",
    "RIGHT",
    "ROUND",
    "ROUNDDOWN",
    "ROUNDUP",
    "ROW",
    "SMALL",
    "SQRT",
    "SUBSTITUTE",
    "SUM",
    "SUMIF",
    "SUMIFS",
    "TODAY",
    "TRIM",
    "UPPER",
    "VLOOKUP",
    "WEEKDAY",
    "XNPV",
    "YEAR",
];

/// The most of a sheet's name that Excel takes.
const NAME: usize = 31;

pub fn write(s: &Source, to: &Path) -> Result<(), String> {
    build(s)
        .and_then(|mut book| book.save_to_buffer())
        .map_err(|e| format!("Couldn’t make the workbook: {e}"))
        .and_then(|bytes| {
            crate::files::replace(to, &bytes).map_err(|e| format!("{}: {e}", to.display()))
        })
}

fn rgb(c: rune::Color) -> Color {
    let hex = c.hex();
    Color::RGB(u32::from_str_radix(&hex[1..7], 16).unwrap_or(0))
}

/// The table's name as a sheet can be called.
fn sheet_name(title: &str) -> String {
    let stem = title.rsplit_once('.').map_or(title, |(s, _)| s);
    let clean: String = (stem.chars())
        .map(|c| if "[]:*?/\\'".contains(c) { ' ' } else { c })
        .take(NAME)
        .collect();
    match clean.trim() {
        "" => "Table".into(),
        // Excel keeps this one for itself, and the other is taken.
        s if ["history", "summary"].contains(&s.to_lowercase().as_str()) => format!("{s} table"),
        s => s.into(),
    }
}

/// How Excel writes a value as the table does.
fn pattern(format: Format, decimals: Option<u8>, cur: Option<Cur>) -> Option<String> {
    let places = |n: usize| match n {
        0 => String::new(),
        n => format!(".{}", "0".repeat(n)),
    };
    let given = decimals.map(usize::from);
    if let Some(cur) = cur {
        let n = given.unwrap_or(cur.places());
        let sign = cur.symbol().unwrap_or(cur.code()).replace('"', "");
        return Some(format!("\"{sign}\" #,##0{}", places(n)));
    }
    Some(match (format, given) {
        (Format::Percent, n) => format!("0{}%", places(n.unwrap_or(1))),
        (Format::Date, _) => "yyyy-mm-dd".into(),
        (Format::DateTime, _) => "yyyy-mm-dd hh:mm".into(),
        (Format::Text, _) => "@".into(),
        (_, Some(n)) => format!("#,##0{}", places(n)),
        _ => return None,
    })
}

/// A formula in Excel's words, when it has them all.
fn excel(s: &Source, at: Pos, input: &str) -> Option<String> {
    let body = input.strip_prefix('=')?;
    let (tokens, whole) = tokenize(body);
    let names = crate::engine::eval::Names::of(&s.sheet);
    let rows = s.data_rows();
    let mut out = String::from("=");
    let mut last = 0;
    for (i, t) in tokens.iter().enumerate() {
        out.push_str(&body[last..t.span.start]);
        last = t.span.end;
        let near = |i: Option<usize>| i.and_then(|i| tokens.get(i)).map(|t| &t.tok);
        // Several cells at once mean different things to the two, unless a function takes them.
        let alone = matches!(near(i.checked_sub(1)), Some(Tok::Open | Tok::Comma))
            && matches!(near(Some(i + 1)), Some(Tok::Close | Tok::Comma));
        let column = |name: &str, this: bool| {
            let col = crate::engine::col_name(names.find(name)?);
            if this {
                return Some(format!("${col}{}", at.row + 1));
            }
            (alone && !rows.is_empty())
                .then(|| format!("${col}${}:${col}${}", rows.start + 1, rows.end))
        };
        match &t.tok {
            Tok::Name(n) if near(Some(i + 1)) == Some(&Tok::Open) => {
                if !SHARED.contains(&n.as_str()) {
                    return None;
                }
                out.push_str(n);
            }
            Tok::Name(n) if matches!(n.as_str(), "TRUE" | "FALSE") => out.push_str(n),
            Tok::Name(_) => out.push_str(&column(&body[t.span.clone()], false)?),
            Tok::Column { name, this } => out.push_str(&column(name, *this)?),
            Tok::Ref(r) if r.end.is_some() && !alone => return None,
            Tok::Far(_) | Tok::Err(_) => return None,
            _ => out.push_str(&body[t.span.clone()]),
        }
    }
    whole.then_some(out)
}

fn build(s: &Source) -> Result<Workbook, XlsxError> {
    let t = theme(false);
    let mut book = Workbook::new();
    let look = &s.sheet.look;
    if !look.title.is_empty() {
        let about = rust_xlsxwriter::DocProperties::new().set_title(&look.title);
        book.set_properties(&about);
    }
    cells(
        s,
        &t,
        book.add_worksheet().set_name(sheet_name(&s.title()))?,
    )?;
    if look.has_top() {
        summary(s, &t, book.add_worksheet().set_name("Summary")?)?;
    }
    Ok(book)
}

fn cells(s: &Source, t: &Theme, w: &mut Worksheet) -> Result<(), XlsxError> {
    let (sheet, calc) = (&s.sheet, &s.calc);
    let (cols, rows) = calc.extent(sheet);
    let data = s.data_rows();
    let look = &sheet.look;
    for c in 0..cols {
        w.set_column_width_pixels(c as u16, sheet.width(c).clamp(20.0, 1700.0) as u16)?;
        if sheet.is_hidden(c) {
            w.set_column_hidden(c as u16)?;
        }
        let choices = look.choices(c);
        // Excel stops at 255 letters; a longer list is only a list here.
        if !data.is_empty()
            && !choices.is_empty()
            && let Ok(v) = DataValidation::new().allow_list_strings(choices)
        {
            w.add_data_validation(data.start, c as u16, data.end - 1, c as u16, &v)?;
        }
    }
    for p in Rect::new(Pos::new(0, 0), Pos::new(cols.max(1) - 1, rows.max(1) - 1)).iter() {
        let style = sheet.style(p);
        let wear = calc.top.wear(p);
        let found = calc.values().get(&p);
        let heading = sheet.header && p.row == 0;
        let (value, format) = found.map_or((&Value::Empty, Format::Auto), |c| (&c.value, c.format));
        let decimals =
            (style.decimals).or_else(|| sheet.columns.get(&p.col).and_then(|c| c.decimals));
        let mut f = Look::new();
        if let Some(n) = pattern(format, decimals, value.currency())
            && !heading
        {
            f = f.set_num_format(n);
        }
        if style.bold || wear.bold || heading {
            f = f.set_bold();
        }
        if style.italic {
            f = f.set_italic();
        }
        if let Some(n) = style.size {
            // Points for pixels, as the usual 13 is 11 there.
            f = f.set_font_size((f64::from(n) * 11.0 / 13.0).round());
        }
        let (fill, solid) = match wear.fill {
            Some(fill) => (Some(fill), wear.solid),
            None => (style.fill, style.solid),
        };
        let accent = look.accent.filter(|_| heading);
        if let Some(tint) = accent.or(fill) {
            let (back, ink) = if solid || accent.is_some() {
                t.solid(tint)
            } else {
                (t.fill(tint), t.text_on(Some(tint)))
            };
            f = f.set_background_color(rgb(back)).set_font_color(rgb(ink));
        }
        if let Some(ink) = wear.color.or(style.color) {
            f = f.set_font_color(rgb(t.ink(ink)));
        }
        if let Some(a) = style.align {
            f = f.set_align(match a {
                HAlign::Left => FormatAlign::Left,
                HAlign::Center => FormatAlign::Center,
                HAlign::Right => FormatAlign::Right,
            });
        }
        if look.wraps(p.col) {
            f = f.set_text_wrap().set_align(FormatAlign::Top);
        }
        match style.line {
            Some(Line::Above) => f = f.set_border_top(FormatBorder::Thin),
            Some(Line::Below) => f = f.set_border_bottom(FormatBorder::Thin),
            Some(Line::Both) => {
                f = (f.set_border_top(FormatBorder::Thin)).set_border_bottom(FormatBorder::Thin);
            }
            Some(Line::Box) => f = f.set_border(FormatBorder::Thin),
            None => {}
        }
        let (row, col) = (p.row, p.col as u16);
        let title = look.columns.get(&p.col).and_then(|k| k.title.as_ref());
        if let Some(title) = title.filter(|_| heading) {
            w.write_string_with_format(row, col, title, &f)?;
            continue;
        }
        let input = sheet.input(p);
        if let Some(formula) = (input.starts_with('=') && calc.spill(p).is_none())
            .then(|| excel(s, p, input))
            .flatten()
            && !matches!(value, Value::Err(_))
        {
            let result = match value {
                Value::Bool(b) => if *b { "TRUE" } else { "FALSE" }.into(),
                Value::Text(text) => text.to_string(),
                v => v.number().map_or_else(String::new, |n| n.to_string()),
            };
            let formula = Formula::new(formula).set_result(result);
            w.write_formula_with_format(row, col, formula, &f)?;
            continue;
        }
        match value {
            Value::Empty if f == Look::new() => {}
            Value::Empty => {
                w.write_blank(row, col, &f)?;
            }
            Value::Num(n) | Value::Money(n, _) => {
                w.write_number_with_format(row, col, *n, &f)?;
            }
            Value::Bool(b) => {
                w.write_boolean_with_format(row, col, *b, &f)?;
            }
            Value::Text(text) => {
                w.write_string_with_format(row, col, text.to_string(), &f)?;
            }
            // Drawn as blocks: ▁▃█.
            Value::Spark(_) => {
                w.write_string_with_format(row, col, calc.display(sheet, p), &f)?;
            }
            Value::Err(e) => {
                w.write_string_with_format(row, col, e.text(), &f)?;
            }
        }
    }
    let first = u32::from(sheet.header);
    if first > 0 || sheet.freeze > 0 {
        w.set_freeze_panes(first, sheet.freeze as u16)?;
    }
    if first > 0 && !data.is_empty() && sheet.data().0 > 0 {
        w.autofilter(0, 0, data.end - 1, sheet.data().0 as u16 - 1)?;
        w.set_repeat_rows(0, 0)?;
    }
    // On paper: A4, as wide as one page and as many as it takes.
    w.set_paper_size(9).set_print_fit_to_pages(1, 0);
    let wide: f32 = (0..cols).map(|c| sheet.width(c)).sum();
    if wide > 800.0 {
        w.set_landscape();
    }
    Ok(())
}

/// Writes a figure as a number where it is one.
fn figure(
    w: &mut Worksheet,
    at: (u32, u16),
    f: &Figure,
    decimals: Option<u8>,
    look: Look,
) -> Result<(), XlsxError> {
    match (&f.value, f.value.number()) {
        (Value::Num(_) | Value::Money(..), Some(n)) => {
            let look = match pattern(f.format, decimals, f.value.currency()) {
                Some(p) => look.set_num_format(p),
                None => look.set_num_format("#,##0.##"),
            };
            w.write_number_with_format(at.0, at.1, n, &look)?;
        }
        _ => {
            w.write_string_with_format(at.0, at.1, f.shown(decimals, false), &look)?;
        }
    }
    Ok(())
}

/// The title, cards and charts. What the charts draw is written out below them, so that they
/// can be changed there.
fn summary(s: &Source, t: &Theme, w: &mut Worksheet) -> Result<(), XlsxError> {
    /// How many rows a chart lies over.
    const HIGH: u32 = 16;
    let look = &s.sheet.look;
    let muted = Look::new().set_font_color(rgb(t.muted));
    w.set_screen_gridlines(false);
    w.set_column_width_pixels(0, 260)?;
    for c in 1..=8 {
        w.set_column_width_pixels(c, 130)?;
    }
    let mut row = 0;
    if !look.title.is_empty() {
        let f = Look::new().set_bold().set_font_size(16);
        w.write_string_with_format(row, 0, &look.title, &f)?;
        row += 1;
    }
    if !look.note.is_empty() {
        w.write_string_with_format(row, 0, &look.note, &muted)?;
        row += 1;
    }
    row += u32::from(row > 0);
    for (c, shown) in look.cards.iter().zip(&s.calc.top.cards) {
        w.write_string(row, 0, &c.label)?;
        let mut f = Look::new().set_bold().set_align(FormatAlign::Right);
        if let Some(tint) = c.tint(shown.sign) {
            f = f.set_font_color(rgb(t.ink(tint)));
        }
        let mut value = shown.value.clone();
        if c.percent {
            value.format = Format::Percent;
        }
        figure(w, (row, 1), &value, c.decimals, f)?;
        if shown.note != Figure::default() {
            figure(
                w,
                (row, 2),
                &shown.note,
                None,
                muted.clone().set_align(FormatAlign::Left),
            )?;
        }
        row += 1;
    }
    row += u32::from(!look.cards.is_empty());
    let accent = look.accent.unwrap_or(Tint::Accent);
    let drawn: Vec<_> = (look.charts.iter().zip(&s.calc.top.plots).enumerate())
        .filter(|(_, (_, p))| p.error.is_none() && !p.labels.is_empty())
        .collect();
    let mut table = row + drawn.len().div_ceil(2) as u32 * (HIGH + 1) + 1;
    for (k, (_, (c, plot))) in drawn.into_iter().enumerate() {
        let count = plot.values.iter().map(Vec::len).max().unwrap_or(0) as u32;
        if count == 0 {
            continue;
        }
        // The numbers.
        let bold = Look::new().set_bold();
        w.write_string_with_format(table, 0, &c.title, &bold)?;
        for (i, _) in plot.values.iter().enumerate() {
            let name = c.names.get(i).or(c.values.get(i)).map_or("", |n| n);
            let right = bold.clone().set_align(FormatAlign::Right);
            w.write_string_with_format(table, i as u16 + 1, name, &right)?;
        }
        let first = table + 1;
        for (r, label) in plot.labels.iter().take(count as usize).enumerate() {
            w.write_string(first + r as u32, 0, label)?;
        }
        for (i, values) in plot.values.iter().enumerate() {
            let like = plot.like.get(i).cloned().unwrap_or_default();
            let f = match pattern(like.format, None, like.value.currency()) {
                Some(p) => Look::new().set_num_format(p),
                None => Look::new(),
            };
            for (r, n) in values.iter().enumerate().filter(|(_, n)| n.is_finite()) {
                w.write_number_with_format(first + r as u32, i as u16 + 1, *n, &f)?;
            }
        }
        let last = first + count - 1;
        // And what draws them.
        let kind = match c.kind {
            ChartKind::Bars => ChartType::Bar,
            ChartKind::Columns => ChartType::Column,
            ChartKind::Line => ChartType::Line,
            ChartKind::Donut => ChartType::Doughnut,
            ChartKind::Scatter => ChartType::Scatter,
        };
        let mut chart = Chart::new(kind);
        chart.title().set_name(&c.title);
        let mut font = ChartFont::new();
        chart.title().set_font(font.set_size(12));
        let tint = |i: usize| {
            let given = c.colors.get(i).copied();
            rgb(t.mark(given.unwrap_or_else(|| crate::top::cycle(t, accent, i))))
        };
        let mut series: Vec<(u16, u16)> =
            (0..plot.values.len()).map(|i| (i as u16 + 1, 0)).collect();
        if c.kind == ChartKind::Scatter {
            series = vec![(2, 1)];
        }
        let many = series.len() > 1;
        for (i, (values, labels)) in series.into_iter().enumerate() {
            let line = chart.add_series();
            line.set_values(("Summary", first, values, last, values))
                .set_categories(("Summary", first, labels, last, labels))
                .set_name(("Summary", table, values));
            let mut f = ChartFormat::new();
            match c.kind {
                ChartKind::Line => {
                    line.set_format(f.set_line(ChartLine::new().set_color(tint(i)).set_width(2)));
                }
                ChartKind::Scatter => {
                    let fill = ChartSolidFill::new().set_color(tint(i)).clone();
                    line.set_marker(
                        ChartMarker::new()
                            .set_type(ChartMarkerType::Circle)
                            .set_size(7)
                            .set_format(f.set_solid_fill(&fill)),
                    );
                }
                ChartKind::Donut => {
                    let points: Vec<ChartPoint> = (0..count as usize)
                        .map(|i| {
                            let mut f = ChartFormat::new();
                            f.set_solid_fill(ChartSolidFill::new().set_color(tint(i)));
                            ChartPoint::new().set_format(&mut f)
                        })
                        .collect();
                    line.set_points(&points);
                }
                ChartKind::Bars | ChartKind::Columns => {
                    line.set_format(f.set_solid_fill(ChartSolidFill::new().set_color(tint(i))));
                    line.set_gap(60);
                }
            }
        }
        if c.kind == ChartKind::Bars {
            // The first at the top, as it is here.
            chart.y_axis().set_reverse();
        }
        if c.kind == ChartKind::Scatter {
            let name = |i: usize| c.names.get(i).or(c.values.get(i)).map_or("", |n| n);
            chart.x_axis().set_name(name(0));
            chart.y_axis().set_name(name(1));
        }
        if !many && c.kind != ChartKind::Donut {
            chart.legend().set_hidden();
        }
        chart.set_width(510).set_height(310);
        let (r, side) = (k as u32 / 2, k % 2);
        w.insert_chart(row + r * (HIGH + 1), if side == 0 { 0 } else { 3 }, &chart)?;
        table = last + 3;
    }
    w.set_paper_size(9)
        .set_print_fit_to_pages(1, 0)
        .set_landscape();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sheet_has_a_name_that_excel_takes() {
        assert_eq!(sheet_name("in/out: 2026.csv"), "in out  2026");
        assert_eq!(sheet_name("history.csv"), "history table");
        assert_eq!(sheet_name(&"x".repeat(50)).len(), NAME);
    }

    #[test]
    fn numbers_look_as_they_do_here() {
        let shown = |f, d, c: Option<&str>| pattern(f, d, c.and_then(Cur::new)).unwrap_or_default();
        assert_eq!(shown(Format::Currency, None, Some("EUR")), "\"€\" #,##0.00");
        assert_eq!(shown(Format::Currency, None, Some("JPY")), "\"¥\" #,##0");
        assert_eq!(shown(Format::Percent, Some(0), None), "0%");
        assert_eq!(shown(Format::Auto, None, None), "");
    }
}
