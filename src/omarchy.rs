//! Follows Omarchy: the theme's colours, the system font, and how round windows are.
//!
//! Read straight from what Omarchy keeps for every app, so there is no hook to install, and
//! watched, so a change of theme recolours the open window.

use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime};

use rune::AppHandle;
use toml_edit::DocumentMut;

use crate::app::App;
use crate::palette::{Palette, Rgb};

/// How often to look for a new theme. Each look is a few `stat` calls.
const LOOK: Duration = Duration::from_millis(400);

/// Where the theme in use is, newest layout first.
const THEMES: [&str; 2] = [
    ".local/state/omarchy/current/theme",
    ".config/omarchy/current/theme",
];

fn colors_file() -> Option<PathBuf> {
    let home = std::env::home_dir()?;
    THEMES
        .iter()
        .map(|t| home.join(t).join("colors.toml"))
        .find(|f| f.is_file())
}

/// The colours in a theme's `colors.toml`. Older themes number the terminal's colours instead of
/// naming them.
pub fn parse(text: &str) -> Option<Palette> {
    let doc = text.parse::<DocumentMut>().ok()?;
    let get = |names: &[&str]| {
        names
            .iter()
            .find_map(|n| doc.get(n)?.as_str().and_then(Rgb::parse))
    };
    let bg = get(&["background", "bg", "color0"])?;
    let fg = get(&["foreground", "fg", "color7"])?;
    let red = get(&["red", "color1"]).unwrap_or(fg);
    let yellow = get(&["yellow", "color3"]).unwrap_or(fg);
    let blue = get(&["blue", "color4"]).unwrap_or(fg);
    let accent = get(&["accent"]).unwrap_or(blue);
    let dark = match doc.get("mode").and_then(|m| m.as_str()) {
        Some(mode) => mode != "light",
        None => bg.color().luminance() < fg.color().luminance(),
    };
    Some(Palette {
        dark,
        bg,
        fg,
        accent,
        border: get(&["hyprland_active_border", "active_border_color"]).unwrap_or(accent),
        red,
        orange: get(&["orange"]).unwrap_or(red.mix(yellow, 0.5)),
        yellow,
        green: get(&["green", "color2"]).unwrap_or(fg),
        cyan: get(&["cyan", "color6"]).unwrap_or(fg),
        blue,
        magenta: get(&["magenta", "purple", "color5"]).unwrap_or(fg),
        rounding: 0.0,
    })
}

/// The theme in use, or nothing on a desktop that isn't Omarchy.
pub fn palette() -> Option<Palette> {
    let text = std::fs::read_to_string(colors_file()?).ok()?;
    parse(&text).map(|p| Palette {
        rounding: rounding().unwrap_or(0.0),
        ..p
    })
}

fn output(program: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(program).args(args).output().ok()?;
    let text = String::from_utf8(out.stdout).ok()?;
    (out.status.success() && !text.trim().is_empty()).then(|| text.trim().to_string())
}

/// Hyprland's window rounding, which `omarchy hyprland corners` and themes set.
fn rounding() -> Option<f32> {
    let said = output("hyprctl", &["-j", "getoption", "decoration:rounding"])?;
    let said: serde_json::Value = serde_json::from_str(&said).ok()?;
    Some(said["int"].as_f64()? as f32)
}

/// The font `omarchy font set` chose, which is what fontconfig calls monospace.
pub fn font() -> Option<String> {
    output("fc-match", &["-f", "%{family[0]}", "monospace"])
}

/// Which file is at `path`, and when it changed. A theme's files may keep the dates they were
/// packaged with, so the date alone wouldn't tell one from the next.
type Seen = Option<(u64, SystemTime)>;

fn seen(path: &Path) -> Seen {
    let file = path.metadata().ok()?;
    Some((file.ino(), file.modified().ok()?))
}

/// Changes whenever the theme, the font or the corners may have.
fn stamp() -> Option<[Seen; 3]> {
    let home = std::env::home_dir()?;
    Some([
        seen(&colors_file()?),
        seen(&home.join(".config/fontconfig/fonts.conf")),
        seen(&home.join(".local/state/omarchy/toggles/hypr")),
    ])
}

/// Repaints the window whenever Omarchy changes its look.
pub fn watch(app: AppHandle<App>) {
    let Some(mut last) = stamp() else { return };
    // Hyprland takes up new corners a moment after they are written, so every change is read twice.
    let mut again = false;
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(LOOK);
            // Switching replaces the theme's folder, so for a moment there may be none.
            let Some(now) = stamp() else { continue };
            if now == last && !again {
                continue;
            }
            let Some(palette) = palette() else { continue };
            again = now != last;
            last = now;
            let font = font();
            app.update_if(move |s, _| {
                if let Some(font) = font {
                    rune::text::choose_families(&font, &font);
                }
                let new = s.desktop != Some(palette);
                s.desktop = Some(palette);
                new
            });
        }
    });
}

#[cfg(test)]
pub mod tests {
    use super::*;

    const STOCK: &str = include_str!("../assets/omarchy-themes.toml");

    pub fn stock() -> Vec<(&'static str, Palette)> {
        STOCK
            .split("\n[")
            .skip(1)
            .map(|theme| {
                let (name, colors) = theme.split_once("]\n").unwrap();
                (name, parse(colors).unwrap())
            })
            .collect()
    }

    #[test]
    fn reads_every_stock_theme() {
        let all = stock();
        assert_eq!(all.len(), 24);
        let light: Vec<_> = all.iter().filter(|(_, p)| !p.dark).map(|t| t.0).collect();
        assert_eq!(
            light,
            [
                "catppuccin-latte",
                "flexoki-light",
                "lupine",
                "rose-pine",
                "white"
            ]
        );
        let hackerman = all.iter().find(|t| t.0 == "hackerman").unwrap().1;
        assert_eq!(hackerman.border, Rgb::hex(0x26_A269));
    }

    #[test]
    fn reads_themes_that_number_their_colours() {
        let p = parse(
            "background = \"#101010\"\nforeground = \"#eeeeee\"\ncolor1 = \"#ff0000\"\n\
             color3 = \"#ffff00\"\ncolor4 = \"#0000ff\"\n",
        )
        .unwrap();
        assert!(p.dark);
        assert_eq!(p.red, Rgb::hex(0xFF_0000));
        assert_eq!(p.accent, Rgb::hex(0x00_00FF));
        assert_eq!(p.border, p.accent);
        assert!(parse("accent = \"#ffffff\"").is_none());
        assert!(parse("not a theme").is_none());
    }
}
