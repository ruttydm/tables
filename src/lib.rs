//! Tables: a small, quick spreadsheet.

#![forbid(unsafe_code)]

mod actions;
#[cfg(unix)]
mod agent;
mod app;
#[cfg(not(target_arch = "wasm32"))]
mod cli;
#[cfg(unix)]
mod connect;
mod edit;
mod engine;
#[cfg(not(target_arch = "wasm32"))]
mod files;
mod find;
mod folders;
mod grid;
mod links;
#[cfg(unix)]
mod mcp;
#[cfg(target_os = "linux")]
mod omarchy;
#[cfg(not(target_arch = "wasm32"))]
mod open;
mod palette;
mod samples;
mod store;
mod swipe;
#[cfg(not(target_arch = "wasm32"))]
mod sync;
mod theme;
mod top;
mod ui;
#[cfg(test)]
mod ui_tests;

use app::App;
use rune::{AppSpec, Titlebar, Tx};
#[cfg(not(target_arch = "wasm32"))]
use rune::{MenuItem, Shortcut};

fn spec(init: fn() -> App) -> AppSpec<App> {
    AppSpec {
        min_size: Some((720.0, 420.0)),
        families: if cfg!(target_os = "macos") {
            ("system-ui", "ui-monospace")
        } else {
            ("Inter", "ui-monospace")
        },
        poll: Some(App::poll),
        on_key: Some(App::key),
        ..AppSpec::new("Tables", (1180.0, 760.0), init, ui::view)
    }
}

#[cfg(test)]
fn build(init: fn() -> App) -> rune::App<App> {
    build_from(spec(init))
}

fn build_from(spec: AppSpec<App>) -> rune::App<App> {
    let app = rune::App::new(spec)
        .app_id(app::APP_ID)
        .titlebar(Titlebar::new(ui::BAR_H))
        .on_popup_menu(|s: &mut App, request, _| s.menu = Some(request))
        .on_close(leave)
        .on_quit(leave);
    #[cfg(not(target_arch = "wasm32"))]
    let app = menus().into_iter().fold(app, rune::App::menu_item);
    app
}

/// Keeps everything typed so far before the window goes.
fn leave(s: &mut App, tx: &mut Tx) {
    s.settle(tx);
    #[cfg(not(target_arch = "wasm32"))]
    s.flush();
}

/// The Mac menu bar. Undo, Cut, Copy, Paste and Select All are in the standard Edit menu, which
/// sends the same keys the grid listens for.
#[cfg(not(target_arch = "wasm32"))]
fn menus() -> Vec<MenuItem<App>> {
    macro_rules! item {
        ($menu:literal, $title:literal, $id:literal) => {
            MenuItem::new($title, |s: &mut App, tx: &mut Tx| {
                s.command($id, tx);
            })
            .id($id)
            .menu($menu)
        };
        ($menu:literal, $title:literal, $id:literal, $keys:literal) => {{
            let item = item!($menu, $title, $id);
            match $keys.parse::<Shortcut>() {
                Ok(keys) => item.key_equivalent(keys),
                Err(_) => item,
            }
        }};
    }
    vec![
        item!("File", "New Table", "new", "cmd+n"),
        item!("File", "Open File…", "open", "cmd+o"),
        item!("File", "Import a Copy…", "import"),
        item!("File", "Export CSV…", "export", "cmd+shift+e"),
        item!("File", "Export Excel…", "export-xlsx"),
        item!("File", "Export PDF…", "export-pdf"),
        MenuItem::separator().menu("File"),
        item!("File", "Keep Tables in Folder…", "folder"),
        item!("File", "Connect Claude or ChatGPT…", "agents"),
        item!("Format", "Bold", "bold", "cmd+b"),
        item!("Format", "Italic", "italic", "cmd+i"),
        MenuItem::separator().menu("Format"),
        item!("Format", "Automatic", "auto"),
        item!("Format", "Number", "number"),
        item!("Format", "Currency", "currency"),
        item!("Format", "Percent", "percent"),
        item!("Format", "Date", "date"),
        item!("Format", "Date and Time", "date-time"),
        item!("Format", "Plain Text", "text"),
        item!("Table", "Insert Row Above", "row-above"),
        item!("Table", "Insert Row Below", "row-below"),
        item!("Table", "Insert Column Before", "col-left"),
        item!("Table", "Insert Column After", "col-right"),
        MenuItem::separator().menu("Table"),
        item!("Table", "Delete Rows", "delete-rows"),
        item!("Table", "Delete Columns", "delete-cols"),
        MenuItem::separator().menu("Table"),
        item!("Table", "Sort Ascending", "sort-up"),
        item!("Table", "Sort Descending", "sort-down"),
        item!("Table", "Fill Down", "fill-down", "cmd+d"),
        item!("Table", "Fill Right", "fill-right", "cmd+r"),
        MenuItem::separator().menu("Table"),
        item!("Table", "Find in Table", "find", "cmd+f"),
        item!("Table", "Find Next", "find-next", "cmd+g"),
        item!("Table", "Find Previous", "find-back", "cmd+shift+g"),
        item!("View", "Keep Columns in View", "freeze"),
        item!("View", "Hide Columns", "hide-cols"),
        item!("View", "Show Hidden Columns", "show-cols"),
        item!("View", "Fit Column Width", "fit-cols"),
        MenuItem::separator().menu("View"),
        item!("View", "Show or Hide Sidebar", "sidebar", "cmd+\\"),
    ]
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen::prelude::wasm_bindgen(start))]
pub fn start() {
    #[cfg_attr(not(target_os = "linux"), expect(unused_mut))]
    let mut spec = spec(App::launch);
    #[cfg(target_os = "linux")]
    if omarchy::palette().is_some()
        && let Some(font) = omarchy::font()
    {
        let font: &'static str = font.leak();
        spec.families = (font, font);
        theme::use_mono();
    }
    let app = build_from(spec);
    #[cfg(not(target_arch = "wasm32"))]
    let app = {
        let handle = app.handle();
        app.on_ready(move |_| {
            let own = handle.clone();
            handle.update(move |app, _| app.handle = Some(own));
            sync::start(handle.clone());
            open::watch(handle.clone());
            #[cfg(target_os = "linux")]
            omarchy::watch(handle.clone());
            #[cfg(unix)]
            {
                mcp::listen(handle.clone());
                connect::start(handle.clone());
            }
        })
    };
    #[cfg(unix)]
    let app = {
        if std::env::args().any(|a| a == mcp::BEHIND) {
            app.open_inactive()
        } else {
            app
        }
    };
    app.run();
}

/// Runs a command such as `tables show`, and returns its status. `None` when `args` ask for the
/// window.
#[cfg(not(target_arch = "wasm32"))]
pub fn command(args: &[String]) -> Option<u8> {
    cli::wants(args).then(|| cli::run(args))
}

/// Serves Tables to a local agent over standard input and output.
#[cfg(unix)]
pub fn serve_mcp() {
    mcp::serve();
}
