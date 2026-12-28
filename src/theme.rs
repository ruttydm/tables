//! Colours, type, and icons.

use std::sync::atomic::{AtomicBool, Ordering};

use rune::{Color, TextStyle};

use crate::engine::Tint;
use crate::palette::Palette;

/// How many times faster than Rune's defaults everything in the window moves and fades.
pub const PACE: f32 = 2.5;

#[derive(Clone, Copy)]
pub struct Theme {
    pub dark: bool,
    pub bg: Color,
    pub sidebar: Color,
    pub header: Color,
    pub text: Color,
    pub muted: Color,
    /// `muted` on the sidebar, made of translucent text so a selected row's colour shows through.
    pub secondary: Color,
    pub faint: Color,
    /// Lines between cells. See-through, so they also show on a cell's fill.
    pub line: Color,
    /// Lines between parts of the window.
    pub edge: Color,
    pub accent: Color,
    pub on_accent: Color,
    pub hover: Color,
    pub press: Color,
    pub field: Color,
    pub panel: Color,
    pub shadow: Color,
    pub danger: Color,
    /// The desktop's theme, where the window follows one.
    pub desktop: Option<Palette>,
}

pub fn theme(dark: bool) -> Theme {
    let c = Color::srgb;
    if dark {
        Theme {
            dark,
            bg: c(0x1C1C1E),
            sidebar: c(0x262628),
            header: c(0x222224),
            text: c(0xF2F2F5),
            muted: c(0xA1A1A8),
            secondary: Color::srgba(0xF2F2F59A),
            faint: c(0x75757C),
            line: Color::srgba(0xF5F5FF14),
            edge: c(0x37373A),
            accent: c(0x34C15A),
            on_accent: c(0x06270F),
            hover: Color::srgba(0xFFFFFF12),
            press: Color::srgba(0xFFFFFF1F),
            field: Color::srgba(0xFFFFFF14),
            panel: c(0x2C2C2F),
            shadow: Color::srgba(0x00000073),
            danger: c(0xFF6961),
            desktop: None,
        }
    } else {
        Theme {
            dark,
            bg: c(0xFFFFFF),
            sidebar: c(0xF5F5F7),
            header: c(0xFBFBFC),
            text: c(0x1D1D1F),
            muted: c(0x6E6E73),
            secondary: Color::srgba(0x1D1D1F9F),
            faint: c(0x98989D),
            line: Color::srgba(0x00002614),
            edge: c(0xE1E1E5),
            accent: c(0x1F9D4D),
            on_accent: c(0xFFFFFF),
            hover: Color::srgba(0x0000000D),
            press: Color::srgba(0x0000001A),
            field: Color::srgba(0x0000000D),
            panel: c(0xFFFFFF),
            shadow: Color::srgba(0x00000026),
            danger: c(0xD70015),
            desktop: None,
        }
    }
}

impl Theme {
    /// A corner radius, no rounder than the desktop's windows.
    pub fn r(&self, radius: f32) -> f32 {
        self.desktop.map_or(radius, |d| radius.min(d.rounding))
    }

    pub fn fill(&self, t: Tint) -> Color {
        if let Some(rgb) = t.fixed() {
            return Color::srgb(rgb);
        }
        if let Some(d) = &self.desktop {
            return d.fill(t).color();
        }
        // Each of `Tint::ALL`, pale to deep. A shade has one lightness across colours, so
        // default text reads on every one, except that yellow sits a little lighter: a yellow
        // as dark as the others turns mustard.
        #[rustfmt::skip]
        const LIGHT: [[u32; 4]; 9] = [
            [0xF6F6F8, 0xE6E6EA, 0xCDCDD6, 0xB0B0BD], // Gray
            [0xFEF4F3, 0xFFDDDB, 0xFFB9B6, 0xFF8987], // Red
            [0xFEF7F2, 0xFFE1D0, 0xFFC09A, 0xFF934A], // Orange
            [0xFFF9E2, 0xFFECB3, 0xFFD86C, 0xF8C20D], // Yellow
            [0xEFFAF1, 0xD0F0D5, 0x9FE0AC, 0x5FCC7C], // Green
            [0xECFAFA, 0xC5F0EF, 0x84E0DF, 0x07CACA], // Teal
            [0xF2F7FE, 0xD7E8FE, 0xADD1FE, 0x7AB4FE], // Blue
            [0xF8F5FF, 0xE9E1FF, 0xD4C2FF, 0xBC9CFF], // Purple
            [0xFFF3F8, 0xFFDBEA, 0xFFB4D7, 0xFB83BF], // Pink
        ];
        #[rustfmt::skip]
        const DARK: [[u32; 4]; 9] = [
            [0x202021, 0x323235, 0x48484E, 0x61616A], // Gray
            [0x271E1D, 0x472928, 0x6D3635, 0x984343], // Red
            [0x261F1A, 0x452C1D, 0x6A3B1D, 0x934C17], // Orange
            [0x29210D, 0x443203, 0x614700, 0x825E00], // Yellow
            [0x1C221D, 0x233927, 0x285433, 0x2A733F], // Green
            [0x1A2222, 0x193939, 0x065454, 0x047070], // Teal
            [0x1C2128, 0x233449, 0x2A4A73, 0x3063A1], // Blue
            [0x211F27, 0x362E47, 0x4E3F6E, 0x6A519A], // Purple
            [0x261E21, 0x442936, 0x68364F, 0x90436B], // Pink
        ];
        // The accent is this theme's green.
        let (color, shade) = t.place().unwrap_or((Tint::GREEN, Tint::LIGHT));
        let shades = if self.dark { &DARK } else { &LIGHT };
        Color::srgb(shades[color as usize][shade as usize])
    }

    /// Text of no chosen colour, on a cell's fill. A fixed fill can be dark in light mode or the
    /// reverse, so its text is whichever of black and white stands out more.
    pub fn text_on(&self, fill: Option<Tint>) -> Color {
        let Some(rgb) = fill.and_then(Tint::fixed) else {
            return self.text;
        };
        let part = |shift: u32| {
            let c = f64::from(rgb >> shift & 0xFF) / 255.0;
            if c <= 0.040_45 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        let light = 0.2126 * part(16) + 0.7152 * part(8) + 0.0722 * part(0);
        // Where both have the same WCAG contrast.
        Color::srgb(if light > 0.205 { 0x1D_1D1F } else { 0xFF_FFFF })
    }

    pub fn ink(&self, t: Tint) -> Color {
        if let Some(rgb) = t.fixed() {
            return Color::srgb(rgb);
        }
        if let Some(d) = &self.desktop {
            return d.ink(t).color();
        }
        Color::srgb(match (t, self.dark) {
            (Tint::Gray, false) => 0x75757A,
            (Tint::Red, false) => 0xD0021B,
            (Tint::Orange, false) => 0xC04C00,
            (Tint::Yellow, false) => 0x8F6B00,
            (Tint::Green | Tint::Accent, false) => 0x1B8040,
            (Tint::Teal, false) => 0x0B7A84,
            (Tint::Blue, false) => 0x0A62D0,
            (Tint::Purple, false) => 0x7D3FC2,
            (Tint::Pink, false) => 0xC4276B,
            (Tint::Gray, true) => 0x9A9AA0,
            (Tint::Red, true) => 0xFF7B74,
            (Tint::Orange, true) => 0xFFA24D,
            (Tint::Yellow, true) => 0xF7CE46,
            (Tint::Green | Tint::Accent, true) => 0x4CD673,
            (Tint::Teal, true) => 0x5CD5DE,
            (Tint::Blue, true) => 0x6CAEFF,
            (Tint::Purple, true) => 0xC79BFF,
            (Tint::Pink, true) => 0xFF86B5,
            (Tint::Shade { color, .. }, _) => return self.ink(Tint::ALL[color as usize]),
            (Tint::Black | Tint::White | Tint::Tailwind { .. }, _) => unreachable!("fixed"),
        })
    }

    /// A cell filled with a colour at full strength, and text that reads on it.
    pub fn solid(&self, t: Tint) -> (Color, Color) {
        if t.fixed().is_some() {
            return (self.fill(t), self.text_on(Some(t)));
        }
        let t = t.plain();
        if let Some(d) = &self.desktop {
            let (face, ink) = d.solid(t);
            return (face.color(), ink.color());
        }
        if self.dark {
            (self.fill(t).mix(self.ink(t), 0.22), self.text)
        } else {
            (self.ink(t), self.bg)
        }
    }

    /// Bars and lines in charts, and shades behind numbers when paler.
    pub fn mark(&self, t: Tint) -> Color {
        if let Some(rgb) = t.fixed() {
            return Color::srgb(rgb);
        }
        let t = t.plain();
        if let Some(d) = &self.desktop {
            return d.mark(t).color();
        }
        if self.dark {
            return self.ink(t).mix(self.bg, 0.12);
        }
        Color::srgb(match t {
            Tint::Gray => 0xA3A3AA,
            Tint::Red => 0xEF5350,
            Tint::Orange => 0xF58B3C,
            Tint::Yellow => 0xEDB82E,
            Tint::Green | Tint::Accent => 0x2FB463,
            Tint::Teal => 0x26B0BA,
            Tint::Blue => 0x3B8BF0,
            Tint::Purple => 0x9A6BE0,
            Tint::Pink => 0xEA5C96,
            Tint::Shade { .. } | Tint::Black | Tint::White | Tint::Tailwind { .. } => {
                unreachable!("a plain colour")
            }
        })
    }

    /// Behind every other row.
    pub fn stripe(&self, accent: Option<Tint>) -> Color {
        accent.map_or(self.header, |a| self.bg.mix(self.fill(a), 0.4))
    }

    /// The outline of the nth reference in a formula being edited.
    pub fn reference(&self, n: usize) -> Color {
        const CYCLE: [Tint; 6] = [
            Tint::Blue,
            Tint::Orange,
            Tint::Purple,
            Tint::Pink,
            Tint::Teal,
            Tint::Red,
        ];
        self.ink(CYCLE[n % CYCLE.len()])
    }
}

/// Whether text is set in the desktop's monospace font.
static MONO: AtomicBool = AtomicBool::new(false);

pub fn use_mono() {
    MONO.store(true, Ordering::Relaxed);
}

/// Monospace letters are wider, so they are set a point smaller.
fn is_mono() -> bool {
    MONO.load(Ordering::Relaxed)
}

pub fn font(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(if is_mono() { size - 1.0 } else { size }, weight)
}

/// Cell text. Digits share one width so columns of numbers line up.
pub fn cell_font(bold: bool, italic: bool, size: Option<u8>) -> TextStyle {
    TextStyle {
        features: "'tnum' 1",
        italic,
        ..font(
            size.map_or(13.0, f32::from),
            if bold { 600.0 } else { 400.0 },
        )
    }
}

/// Roughly how wide `s` draws in [`cell_font`]: enough to tell whether it fits its cell.
pub fn sized_width(s: &str, bold: bool, size: f32) -> f32 {
    if is_mono() {
        let cells = |c: char| if c < '\u{1100}' { 0.6 } else { 1.2 };
        return s.chars().map(cells).sum::<f32>() * (size - 1.0);
    }
    let em: f32 = s
        .chars()
        .map(|c| match c {
            'i' | 'j' | 'l' | '.' | ',' | ':' | ';' | '\'' | '|' | '!' => 0.29,
            ' ' | 'f' | 't' | 'r' | 'I' | '(' | ')' | '-' | '/' => 0.38,
            'm' | 'w' | 'M' | 'W' | '%' => 0.92,
            '0'..='9' | '$' | '#' | '+' | '=' => 0.64,
            'A'..='Z' => 0.70,
            c if c.is_ascii() => 0.59,
            _ => 1.0,
        })
        .sum();
    em * size * if bold { 1.04 } else { 1.0 }
}

macro_rules! icons {
    ($($name:ident $body:literal;)*) => {
        $(pub static $name: Icon = Icon::svg(stringify!($name), concat!(
            r#"<svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">"#,
            $body,
            "</svg>"
        ));)*
    };
}

pub mod icons {
    use rune::Icon;
    icons! {
        SIDEBAR r#"<rect x="2.5" y="4" width="15" height="12" rx="2.5"/><path d="M7.75 4v12"/>"#;
        COMPOSE r#"<path d="M16.5 10.5v4a2 2 0 0 1-2 2h-9a2 2 0 0 1-2-2v-9a2 2 0 0 1 2-2h4"/><path d="M8.5 11.5l.5-2.5 6.6-6.6 2 2L11 11z"/>"#;
        SEARCH r#"<circle cx="8.75" cy="8.75" r="5"/><path d="M12.5 12.5l4 4"/>"#;
        BOLD r#"<path stroke-width="2" d="M6.25 4h4.5a3 3 0 0 1 0 6h-4.5zM6.25 10h5.25a3 3 0 0 1 0 6H6.25z"/>"#;
        ITALIC r#"<path d="M8.5 4h6M5.5 16h6M11.5 4l-3 12"/>"#;
        LEFT r#"<path d="M3.5 5h13M3.5 10h8M3.5 15h11"/>"#;
        CENTER r#"<path d="M3.5 5h13M6 10h8M4.5 15h11"/>"#;
        RIGHT r#"<path d="M3.5 5h13M8.5 10h8M5.5 15h11"/>"#;
        SUM r#"<path d="M14.5 6V4h-9l5 6-5 6h9v-2"/>"#;
        MORE r#"<circle cx="10" cy="10" r="7"/><path stroke-width="1.8" d="M6.9 10h.01M10 10h.01M13.1 10h.01"/>"#;
        CHEVRON r#"<path d="M6.5 8.25L10 11.75l3.5-3.5"/>"#;
        LETTER r#"<path d="M5.5 12.5L10 2.5l4.5 10M7 9.25h6"/>"#;
        BUCKET r#"<path d="M9 3.5l6.5 6.5-5.4 5.4a1.5 1.5 0 0 1-2.1 0l-4.4-4.4a1.5 1.5 0 0 1 0-2.1zM3.4 10h12M7 1.75L9 3.5"/><path d="M17.25 13.25s1.25 1.5 1.25 2.4a1.25 1.25 0 0 1-2.5 0c0-.9 1.25-2.4 1.25-2.4z"/>"#;
        TRASH r#"<path d="M3.5 5.5h13M7.5 5.5V4.5a2 2 0 0 1 2-2h1a2 2 0 0 1 2 2v1M5 5.5l.75 9.6a1.5 1.5 0 0 0 1.5 1.4h5.5a1.5 1.5 0 0 0 1.5-1.4L15 5.5M8 8.5v5M10 8.5v5M12 8.5v5"/>"#;
        COPY r#"<rect x="7" y="7" width="9.5" height="9.5" rx="2"/><path d="M4.75 13A1.75 1.75 0 0 1 3.5 11.25V5.5a2 2 0 0 1 2-2h5.75A1.75 1.75 0 0 1 13 4.75"/>"#;
        CLOUD r#"<path d="M6 15.5a3.75 3.75 0 0 1-.6-7.45 4.75 4.75 0 0 1 9.2.95 3.3 3.3 0 0 1-.35 6.5z"/>"#;
        LAPTOP r#"<rect x="4" y="4.5" width="12" height="8.5" rx="1.5"/><path d="M2.5 15.5h15"/>"#;
        SPARK r#"<path d="M8.5 3.5c.6 4 1.9 5.3 5.9 5.9-4 .6-5.3 1.9-5.9 5.9-.6-4-1.9-5.3-5.9-5.9 4-.6 5.3-1.9 5.9-5.9zM15.5 13v4M13.5 15h4"/>"#;
        FUNNEL r#"<path stroke-width="2" d="M3 4.5h14l-5.5 6.5v5l-3-1.75V11z"/>"#;
        TABLE r#"<rect x="3" y="4" width="14" height="12" rx="2"/><path d="M3 8.25h14M8 8.25V16"/>"#;
        WARN r#"<path d="M10 3.75l7 12.5H3zM10 8.5v3.5M10 14.25h.01"/>"#;
        UP r#"<path d="M6 12l4-4 4 4"/>"#;
        AHEAD r#"<path stroke-width="1.6" d="M8 6l4 4-4 4"/>"#;
        GO r#"<path stroke-width="1.8" d="M7 13l6.5-6.5M8 6h6v6"/>"#;
        FOLDER r#"<path d="M3 6a1.75 1.75 0 0 1 1.75-1.75h3l1.75 2h5.75A1.75 1.75 0 0 1 17 8v6a1.75 1.75 0 0 1-1.75 1.75H4.75A1.75 1.75 0 0 1 3 14z"/>"#;
        CLOSE r#"<path d="M6 6l8 8M14 6l-8 8"/>"#;
        CHECK r#"<path d="M4.5 10.5l3.5 3.5 7.5-8"/>"#;
        RECOVER r#"<path d="M4.5 8.5h7.25a4 4 0 0 1 0 8H8M7.5 5.25L4.25 8.5l3.25 3.25"/>"#;
    }
}
