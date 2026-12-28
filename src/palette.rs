//! A window in the colours of the desktop's theme, worked out from the handful it names.
//!
//! The shades follow Omarchy's own shell: the foreground laid over the background at 4, 8, 12,
//! 18 and 40 percent, flat surfaces, and popups framed in the active window's border.

use rune::{Color, HelpLook};
use rune_kit::{Kit, MenuMetrics, PaletteSeed, Radius};

use crate::engine::Tint;
use crate::theme::{Theme, font};

/// An sRGB colour. Themes are written, and their shades mixed, in sRGB.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgb(pub [f32; 3]);

impl Rgb {
    pub const fn hex(rgb: u32) -> Self {
        let [_, r, g, b] = rgb.to_be_bytes();
        Self([r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0])
    }

    /// The first colour in `s`: `#7aa2f7`, or the start of a border's gradient such as
    /// `rgba(26a269ee) rgba(2ec27eee) 45deg`.
    pub fn parse(s: &str) -> Option<Self> {
        let s = s.trim();
        let digits = s
            .strip_prefix('#')
            .or_else(|| s.strip_prefix("rgba("))
            .or_else(|| s.strip_prefix("rgb("))
            .or_else(|| s.strip_prefix("0x"))?;
        let end = digits
            .find(|c: char| !c.is_ascii_hexdigit())
            .unwrap_or(digits.len());
        // Hyprland's `0xAARRGGBB` leads with alpha; the others end with it.
        let rgb = match (end, s.starts_with("0x")) {
            (6, _) | (8, false) => &digits[..6],
            (8, true) => &digits[2..8],
            _ => return None,
        };
        u32::from_str_radix(rgb, 16).ok().map(Self::hex)
    }

    pub fn mix(self, to: Self, t: f32) -> Self {
        Self(std::array::from_fn(|i| {
            self.0[i] + (to.0[i] - self.0[i]) * t
        }))
    }

    pub fn color(self) -> Color {
        let [r, g, b] = self.0.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8);
        Color::srgb_u8(r, g, b)
    }

    fn from_color(c: Color) -> Self {
        Self([c.r, c.g, c.b].map(|c| {
            let c = c.clamp(0.0, 1.0);
            if c <= 0.003_130_8 {
                c * 12.92
            } else {
                1.055 * c.powf(1.0 / 2.4) - 0.055
            }
        }))
    }

    pub fn contrast(self, with: Self) -> f32 {
        let (a, b) = (self.color().luminance(), with.color().luminance());
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// This colour, made lighter or darker, whichever way `ink` is, only as far as it takes to
    /// read on every one of `on`. It keeps its hue, so red text is still red.
    fn legible(self, on: &[Self], ink: Self, least: f32) -> Self {
        let [l, c, h] = self.lch();
        let end = if ink.lch()[0] > on[0].lch()[0] {
            1.0
        } else {
            0.0
        };
        (0..=20)
            .map(|i| match i {
                0 => self,
                i => Self::from_lch([l + (end - l) * i as f32 / 20.0, c, h]),
            })
            .find(|c| on.iter().all(|on| c.contrast(*on) >= least))
            .unwrap_or(ink)
    }

    /// Lightness, chroma, and hue in degrees.
    fn lch(self) -> [f32; 3] {
        let [l, a, b, _] = self.color().to_oklab();
        [l, a.hypot(b), b.atan2(a).to_degrees()]
    }

    fn from_lch([l, c, h]: [f32; 3]) -> Self {
        let (sin, cos) = h.to_radians().sin_cos();
        Self::from_color(Color::from_oklab([l, c * cos, c * sin, 1.0]))
    }
}

/// What a desktop theme says.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub dark: bool,
    pub bg: Rgb,
    pub fg: Rgb,
    pub accent: Rgb,
    /// Around the active window, and so around what floats over this one.
    pub border: Rgb,
    pub red: Rgb,
    pub orange: Rgb,
    pub yellow: Rgb,
    pub green: Rgb,
    pub cyan: Rgb,
    pub blue: Rgb,
    pub magenta: Rgb,
    /// How far the compositor rounds a window's corners. Nothing here is rounder.
    pub rounding: f32,
}

/// The least colour a tint has, so that a filled cell never passes for a grey one.
const LEAST_CHROMA: f32 = 0.075;
/// How far, in degrees, a theme's red may be from red and still be one.
const HUE_ROOM: f32 = 32.0;

impl Palette {
    /// The background with some of the foreground over it.
    pub fn over(&self, t: f32) -> Rgb {
        self.bg.mix(self.fg, t)
    }

    /// A theme's colour for `t`. Some themes give several names one colour, or none at all; cells
    /// marked red and green have to stay apart in those too, so the hue is then the name's own,
    /// at the theme's lightness.
    pub fn tint(&self, t: Tint) -> Rgb {
        let (own, hue) = match t.plain() {
            Tint::Gray => return self.over(0.55),
            // A grey accent stays grey.
            Tint::Accent if self.accent.lch()[1] < 0.03 => return self.over(0.55),
            Tint::Accent => return self.accent,
            Tint::Red => (self.red, 22.0),
            Tint::Orange => (self.orange, 52.0),
            Tint::Yellow => (self.yellow, 88.0),
            Tint::Green => (self.green, 145.0),
            Tint::Teal => (self.cyan, 195.0),
            Tint::Blue => (self.blue, 258.0),
            Tint::Purple => (self.magenta, 305.0),
            Tint::Pink => (self.magenta.mix(self.red, 0.5), 355.0),
            Tint::Shade { .. } | Tint::Black | Tint::White | Tint::Tailwind { .. } => {
                return Rgb::hex(t.fixed().unwrap_or_default());
            }
        };
        let [l, c, h] = own.lch();
        let off = (h - hue + 540.0).rem_euclid(360.0) - 180.0;
        let near = c > 0.02 && off.abs() <= HUE_ROOM;
        if near && c >= LEAST_CHROMA {
            return own;
        }
        let l = if self.dark {
            l.clamp(0.66, 0.86)
        } else {
            l.clamp(0.45, 0.66)
        };
        let c = if near { LEAST_CHROMA } else { 0.1 };
        Rgb::from_lch([l, c, if near { h } else { hue }])
    }

    /// Behind a cell. The deepest shade is as strong as the theme's text can still be read on, and
    /// the others are spread out below it.
    pub fn fill(&self, t: Tint) -> Rgb {
        let gray = t.plain() == Tint::Gray;
        let face = |much: f32| {
            if gray {
                self.over(much)
            } else {
                self.bg.mix(self.tint(t), much)
            }
        };
        let light = match (gray, self.dark) {
            (true, _) => 0.09,
            (_, true) => 0.24,
            (_, false) => 0.22,
        };
        let Tint::Shade { shade, .. } = t else {
            return face(light);
        };
        let most = if gray { 0.3 } else { 0.62 };
        let deep = (0..=20)
            .map(|i| most + (light - most) * i as f32 / 20.0)
            .find(|m| face(*m).contrast(self.fg) >= 4.5)
            .unwrap_or(light)
            .max(light * 1.4);
        face(match shade {
            0 => light * 0.5,
            2 => (light + deep) / 2.0,
            _ => deep,
        })
    }

    pub fn ink(&self, t: Tint) -> Rgb {
        self.tint(t).legible(&[self.bg, self.fill(t)], self.fg, 4.5)
    }

    /// Bars and lines in charts: the theme's own colour, as long as it can be seen.
    pub fn mark(&self, t: Tint) -> Rgb {
        self.tint(t).legible(&[self.bg], self.fg, 2.0)
    }

    /// A cell filled with a colour at full strength, and text that reads on it.
    pub fn solid(&self, t: Tint) -> (Rgb, Rgb) {
        let face = if self.dark {
            self.bg.mix(self.tint(t), 0.42)
        } else {
            self.ink(t)
        };
        let ink = if face.contrast(self.bg) >= face.contrast(self.fg) {
            self.bg
        } else {
            self.fg
        };
        (face, ink)
    }

    /// The accent, as light or dark as it takes to read on `on`. A grey accent
    /// would look dimmed rather than chosen, so there it is the text's colour.
    pub fn accent_on(&self, on: Rgb) -> Rgb {
        if self.accent.lch()[1] < 0.03 {
            return self.fg;
        }
        self.accent.legible(&[on], self.fg, 4.5)
    }

    /// Behind the table that is open.
    pub fn chosen(&self) -> Rgb {
        self.bg.mix(self.accent, 0.2)
    }

    pub fn theme(&self) -> Theme {
        let c = |t: f32| self.over(t).color();
        let accent = self.accent.legible(&[self.bg], self.fg, 3.0);
        let on_accent = if accent.contrast(self.bg) >= accent.contrast(self.fg) {
            self.bg
        } else {
            self.fg
        };
        Theme {
            dark: self.dark,
            bg: self.bg.color(),
            sidebar: self.bg.color(),
            header: c(0.035),
            text: self.fg.color(),
            muted: self
                .over(0.62)
                .legible(&[self.over(0.08)], self.fg, 4.5)
                .color(),
            secondary: self
                .over(0.72)
                .legible(&[self.over(0.08)], self.fg, 4.5)
                .color(),
            faint: c(0.42),
            // See-through, as they are drawn over fills.
            line: self.fg.color().alpha(0.1),
            edge: c(0.16),
            accent: accent.color(),
            on_accent: on_accent.color(),
            hover: c(0.08),
            press: c(0.18),
            field: c(0.04),
            panel: self.bg.color(),
            shadow: Color::TRANSPARENT,
            danger: self.ink(Tint::Red).color(),
            desktop: Some(*self),
        }
    }

    /// Menus and scroll bars to match.
    pub fn kit(&self, t: &Theme) -> Kit {
        let mut kit = Kit::from_palette(PaletteSeed {
            bg: self.bg.color(),
            fg: self.fg.color(),
            accent: t.accent,
        });
        let r = &kit.radius;
        kit.radius = Radius {
            xs: t.r(r.xs),
            sm: t.r(r.sm),
            md: t.r(r.md),
            lg: t.r(r.lg),
            xl: t.r(r.xl),
        };
        kit.elevation.floating = Vec::new();
        kit.elevation.overlay = Vec::new();
        kit.elevation.md = Vec::new();
        kit.c.hover = t.hover;
        kit.c.pressed = t.press;
        kit.metrics.menu = Some(MenuMetrics {
            padding: 6.0,
            separator_above: 5.0,
            separator_below: 5.0,
            border_width: 2.0,
            border_color: Some(self.border.color()),
            fill: Some(t.panel),
            check_color: Some(t.accent),
            ..MenuMetrics::kit(&kit)
        });
        kit
    }

    /// Tooltips, as the shell frames its own.
    pub fn help(&self, t: &Theme) -> HelpLook {
        HelpLook::system(self.dark)
            .fill(t.panel)
            .ink(t.text)
            .ring(1.0, self.over(0.4).color())
            .radius(t.r(6.0))
            .padding(8.0, 5.0)
            .font(font(12.0, 400.0))
    }
}

// Themes come from Omarchy, which only the Linux app reads.
#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use crate::omarchy;

    /// Omarchy's stock themes, each `colors.toml` as shipped.
    fn stock() -> Vec<(&'static str, Palette)> {
        omarchy::tests::stock()
    }

    #[test]
    fn colours_parse_as_themes_write_them() {
        let blue = Some(Rgb::hex(0x7A_A2F7));
        assert_eq!(Rgb::parse("#7aa2f7"), blue);
        assert_eq!(Rgb::parse("#7AA2F7cc"), blue);
        assert_eq!(Rgb::parse("rgba(7aa2f7ee) rgba(2ec27eee) 45deg"), blue);
        assert_eq!(Rgb::parse("0xee7aa2f7"), blue);
        assert_eq!(Rgb::parse("{{ accent }}"), None);
        assert_eq!(Rgb::parse("#fff"), None);
    }

    #[test]
    fn text_reads_in_every_theme() {
        for (name, p) in stock() {
            let read = |what: &str, ink: Rgb, on: Rgb, least: f32| {
                let got = ink.contrast(on);
                assert!(got >= least, "{name}: {what} is only {got:.2}:1");
            };
            let accent = Rgb::from_color(p.theme().accent);
            read("text", p.fg, p.bg, 4.5);
            read("muted text", Rgb::from_color(p.theme().muted), p.bg, 4.5);
            read("the accent", accent, p.bg, 2.9);
            read(
                "text on the accent",
                Rgb::from_color(p.theme().on_accent),
                accent,
                2.9,
            );
            for t in Tint::ALL {
                read(&t.name(), p.ink(t), p.bg, 4.4);
                read(&t.name(), p.ink(t), p.fill(t), 4.4);
                read(&format!("text on {}", t.name()), p.fg, p.fill(t), 3.0);
            }
        }
    }

    #[test]
    fn a_fills_shades_are_apart_and_text_reads_on_them() {
        for (name, p) in stock() {
            for color in 0..Tint::ALL.len() as u8 {
                let shades = [0, 1, 2, 3].map(|shade| Tint::shaded(color, shade));
                for t in shades {
                    let got = p.fg.contrast(p.fill(t));
                    assert!(got >= 3.0, "{name}: text on {} is {got:.2}:1", t.name());
                }
                for two in shades.windows(2) {
                    let [a, b] = [two[0], two[1]].map(|t| p.fill(t).contrast(p.bg));
                    assert!(
                        b > a * 1.02,
                        "{name}: {} is like {}",
                        two[1].name(),
                        two[0].name()
                    );
                }
            }
        }
    }

    #[test]
    fn coloured_text_keeps_its_colour() {
        for (name, p) in stock() {
            for t in Tint::ALL.into_iter().filter(|t| *t != Tint::Gray) {
                let (ink, tint) = (p.ink(t).lch(), p.tint(t).lch());
                assert!(ink[1] > 0.04, "{name}: {} text is grey", t.name());
                let off = (ink[2] - tint[2] + 540.0).rem_euclid(360.0) - 180.0;
                assert!(
                    off.abs() < 25.0,
                    "{name}: {} text is off by {off}",
                    t.name()
                );
            }
        }
    }

    /// A theme may paint everything green, but a red cell still isn't a green one.
    #[test]
    fn tints_stay_apart_in_every_theme() {
        for (name, p) in stock() {
            let tints = [Tint::Red, Tint::Yellow, Tint::Green, Tint::Blue];
            for (i, a) in tints.iter().enumerate() {
                for b in &tints[i + 1..] {
                    let (x, y) = (p.fill(*a).lch(), p.fill(*b).lch());
                    let ab = |[_, c, h]: [f32; 3]| {
                        let (sin, cos) = h.to_radians().sin_cos();
                        [c * cos, c * sin]
                    };
                    let (x, y) = (ab(x), ab(y));
                    let apart = (x[0] - y[0]).hypot(x[1] - y[1]);
                    assert!(
                        apart > 0.015,
                        "{name}: {} and {} fills are {apart:.3} apart",
                        a.name(),
                        b.name()
                    );
                }
            }
        }
    }
}
