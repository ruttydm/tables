//! The window around the grid: the list of tables, the toolbar, the formula bar, and what floats
//! over them.

use std::borrow::Cow;
use std::rc::Rc;

use rune::{
    Align, Color, Cx, El, Icon, Key, LocalTime, PayloadHover, PointerPress, PopupItem, PopupMenu,
    ScrollSpec, Shadow, Side, Spring, Tx, col, el, icon, row, text, text_input,
};
use rune_kit::{Kit, Menu, MenuMetrics, ScrollBar};

use crate::actions;
use crate::app::{App, Popover, now_ms, now_serial};
use crate::edit::Place;
use crate::engine::locale::Dates;
use crate::engine::{Calc, Cell, Format, HAlign, Pos, Tint, Value, date, locale, value};
use crate::folders::{Dragged, Group, NAME};
use crate::grid;
use crate::store::{self, Doc};
use crate::swipe;
use crate::theme::{PACE, Theme, font, icons, theme};

pub const BAR_H: f32 = 52.0;
const SIDEBAR_W: f32 = 248.0;
const LIST_PAD: f32 = 10.0;
/// How wide a table's row in the list is.
pub const ENTRY_W: f32 = SIDEBAR_W - 2.0 * LIST_PAD;

pub fn view(app: &App, cx: &mut Cx<App>) -> El {
    // Presses in the toolbar leave the keyboard with the grid.
    cx.keyboard_focus_only();
    let dark = app.dark.unwrap_or_else(|| cx.system_dark());
    let t = app.desktop.map_or_else(|| theme(dark), |d| d.theme());
    let kit = if let Some(d) = &app.desktop {
        cx.help_look(d.help(&t));
        d.kit(&t)
    } else {
        let mut kit = Kit::neutral(dark);
        kit.c.bg_accent = t.accent;
        kit.metrics.menu = Some(MenuMetrics {
            padding: 4.0,
            separator_above: 4.0,
            separator_below: 4.0,
            fill: Some(t.panel),
            ..MenuMetrics::kit(&kit)
        });
        kit
    };
    let hair = if cx.env().scale >= 1.5 { 0.5 } else { 1.0 };
    if app.picture {
        // Only the cells, for a picture of a table.
        return row()
            .w_full()
            .h_full()
            .fill(t.bg)
            .child(grid::view(app, &t, &kit, hair));
    }
    let lights = cx.titlebar_inset();

    let main = col()
        .key("main")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .fill(t.bg)
        .child(toolbar(app, &t, if app.sidebar { 0.0 } else { lights }))
        .child(formula_bar(app, &t, hair))
        .children(trouble(app, &t))
        .children(find_bar(app, &t, hair))
        .child(grid::view(app, &t, &kit, hair));
    let mut root = row()
        .w_full()
        .h_full()
        .fill(t.bg)
        .on_paste(|s: &mut App, text: &str, tx: &mut Tx| s.paste(text, tx));
    if app.sidebar {
        root = root.child(sidebar(app, &t, &kit, hair, lights));
    }
    root = root.child(main);
    if let Some(pill) = summary(app, &t) {
        root = root.child(pill);
    }
    if app.editing.is_some() {
        root = root.children(assist(app, &t));
    }
    if let Some(p) = app.popover {
        root = root.child(
            el().key("popover-scrim")
                .absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .hover_passes_below()
                .on_press(|s: &mut App| s.popover = None),
        );
        root = root.child(match p {
            #[cfg(unix)]
            Popover::Agents => agents(app, &t, hair),
            Popover::TextColor | Popover::Fill => palette(app, &t, p),
        });
    }
    if let Some(req) = &app.menu {
        let mut layer = Vec::new();
        Menu::from_popup_menu(
            "menu",
            req,
            |s: &mut App, picked: Option<&str>, tx: &mut Tx| {
                s.menu = None;
                tx.resolve_popup_menu(picked);
            },
        )
        .build(&kit, &mut layer);
        root = root.children(layer);
    }
    root.time_scale(PACE)
}

fn button(t: &Theme, key: &str, label: &str) -> El {
    el().key(key.to_string())
        .role("button")
        .label(label.to_string())
        .help(label.to_string())
        .focusable(true)
        .h(28.0)
        .min_w(28.0)
        .center()
        .radius(t.r(7.0))
        .hover(t.hover)
        .press(t.press)
}

fn icon_button(t: &Theme, key: &str, label: &str, glyph: &'static Icon, on: bool) -> El {
    let b =
        button(t, key, label).child(icon(glyph, 18.0).color(if on { t.accent } else { t.muted }));
    if on { b.fill(on_fill(t)) } else { b }
}

/// The fill of a button that is on, in the toolbar and the sidebar's footer.
fn on_fill(t: &Theme) -> Color {
    t.accent.alpha(0.13)
}

fn command(id: &'static str) -> impl Fn(&mut App, &mut Tx) {
    move |s, tx| {
        s.command(id, tx);
    }
}

fn open_menu(tx: &mut Tx, menu: PopupMenu, anchor: &str) {
    tx.popup_menu(menu, anchor, |s: &mut App, id, tx| {
        if let Some(id) = id {
            s.command(id, tx);
        }
    });
}

// The list of tables

fn sidebar(app: &App, t: &Theme, kit: &Kit, hair: f32, lights: f32) -> El {
    let top = row()
        .w_full()
        .h(BAR_H)
        .items_center()
        .pl(if lights > 0.0 { lights + 8.0 } else { 18.0 })
        .pr(12.0)
        .gap(2.0)
        .window_drag()
        .child(if lights > 0.0 {
            el().grow(1.0)
        } else {
            text("Tables")
                .font(font(15.0, 600.0))
                .color(t.text)
                .grow(1.0)
        })
        .child(
            icon_button(t, "hide-sidebar", "Hide Sidebar", &icons::SIDEBAR, false)
                .on_press(command("sidebar")),
        )
        .child(icon_button(t, "new", "New Table", &icons::COMPOSE, false).on_press(command("new")));

    let query = &app.search.text;
    let mut search = row()
        .mx(12.0)
        .mb(8.0)
        .h(30.0)
        .px(8.0)
        .gap(6.0)
        .items_center()
        .radius(t.r(8.0))
        .fill(t.field)
        .border(if t.desktop.is_some() { 1.0 } else { 0.0 }, t.edge)
        .child(icon(&icons::SEARCH, 15.0).color(t.muted))
        .child(
            text_input(&app.search, font(13.0, 400.0))
                .key("search")
                .label("Search tables")
                .placeholder("Search", t.muted)
                .single_line()
                .color(t.text)
                .caret(t.accent, t.accent.alpha(0.25))
                .align_y(Align::Center)
                .no_focus_ring()
                .grow(1.0)
                .h_full()
                .on_edit(|s: &mut App| &mut s.search)
                .on_submit(|s: &mut App, tx| {
                    let first = s.listed().next().map(|d| d.id.clone());
                    if let Some(id) = first {
                        s.select_doc(&id, tx);
                    }
                }),
        );
    if !query.is_empty() {
        search = search.child(
            el().key("clear-search")
                .role("button")
                .label("Clear search")
                .size(18.0, 18.0)
                .center()
                .radius(t.r(9.0))
                .hover(t.hover)
                .child(icon(&icons::CLOSE, 13.0).color(t.muted))
                .on_press(|s: &mut App| s.search.clear()),
        );
    }

    let today = today();
    let rows: Vec<El> = if app.showing_deleted {
        let now = now_ms();
        (app.deleted.iter())
            .filter(|g| app.listed().any(|d| d.id == g.doc.id))
            .map(|g| deleted_entry(app, t, &g.doc, store::KEEP_MS - (now - g.at)))
            .collect()
    } else if query.trim().is_empty() {
        let mut rows: Vec<El> = (app.folders.all.iter())
            .map(|g| folder(app, t, g, today))
            .collect();
        let loose = app.docs.iter().filter(|d| app.folders.of(&d.id).is_none());
        let loose: Vec<El> = loose.map(|d| entry(app, t, d, false, today)).collect();
        if rows.is_empty() {
            loose
        } else {
            // Dropping a table here takes it out of its folder.
            let rest = col().key("loose").w_full().pt(6.0).gap(2.0).children(loose);
            rows.push(target(app, t, rest, None));
            rows
        }
    } else {
        // What was looked for shows wherever it is.
        app.listed()
            .map(|d| entry(app, t, d, false, today))
            .collect()
    };
    let mut list = col()
        .key("list")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(LIST_PAD)
        .pb(12.0)
        .gap(2.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        });
    list = if rows.is_empty() {
        list.child(
            text("No matches")
                .font(font(13.0, 400.0))
                .color(t.muted)
                .align(Align::Center)
                .w_full()
                .mt(24.0),
        )
    } else {
        list.children(rows)
    };

    let mut bottom = row().mx(LIST_PAD).gap(4.0).items_center();
    #[cfg(not(target_arch = "wasm32"))]
    {
        bottom = bottom.child(storage(app, t).grow(1.0).min_w(0.0));
    }
    #[cfg(target_arch = "wasm32")]
    {
        bottom = bottom.child(el().grow(1.0));
    }
    if !app.deleted.is_empty() {
        let on = app.showing_deleted;
        let count = app.deleted.len().to_string();
        // Tinted like the toolbar's buttons that are on.
        let ink = if on { t.accent } else { t.muted };
        let mut deleted = footer_button(
            t,
            "recently-deleted",
            "Recently Deleted",
            &icons::TRASH,
            count,
            ink,
        )
        .help("Recently Deleted")
        .on_press(command("deleted"));
        if on {
            deleted = deleted.checked(true).fill(on_fill(t));
        }
        bottom = bottom.child(deleted);
    }
    #[cfg(unix)]
    let footer = [agents_button(app, t).map(|b| b.mx(LIST_PAD)), Some(bottom)];
    #[cfg(not(unix))]
    let footer = [Some(bottom)];
    // Spaced so one button's hover never touches the next, and clear of the window's round corner.
    let footer = col()
        .w_full()
        .pt(4.0)
        .pb(10.0)
        .gap(4.0)
        .children(footer.into_iter().flatten());
    row()
        .key("sidebar")
        .w(SIDEBAR_W)
        .h_full()
        .fill(t.sidebar)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .h_full()
                .child(top)
                .child(search)
                .children(app.showing_deleted.then(|| deleted_head(t)))
                .child(list.scroll_bar(kit))
                .child(footer),
        )
        .child(el().w(hair).h_full().fill(t.edge))
}

fn footer_button(
    t: &Theme,
    key: &str,
    label: &str,
    glyph: &'static Icon,
    shown: String,
    ink: Color,
) -> El {
    row()
        .key(key.to_string())
        .role("button")
        .label(label.to_string())
        .focusable(true)
        .h(30.0)
        .px(10.0)
        .gap(6.0)
        .items_center()
        .radius(t.r(8.0))
        .hover(t.hover)
        .child(icon(glyph, 15.0).color(ink))
        .child(text(shown).font(font(12.0, 400.0)).color(ink))
}

/// Offers to connect the apps with agents found on this Mac. Without one there is nothing to offer.
#[cfg(unix)]
fn agents_button(app: &App, t: &Theme) -> Option<El> {
    let agents = &app.connect.agents;
    let on: Vec<&str> = (agents.iter().filter(|a| a.is_connected()))
        .map(|a| a.kind.name())
        .collect();
    let shown = if on.is_empty() {
        let found: Vec<&str> = agents.iter().map(|a| a.kind.name()).collect();
        format!("Connect {}", found.join(" or "))
    } else {
        format!("{} connected", on.join(" and "))
    };
    (!agents.is_empty()).then(|| {
        footer_button(t, "agents", &shown, &icons::SPARK, shown.clone(), t.muted)
            .on_press(command("agents"))
    })
}

/// Where the tables are kept, and the way to change it.
#[cfg(not(target_arch = "wasm32"))]
fn storage(app: &App, t: &Theme) -> El {
    let place = app.place();
    let glyph = if app.link.dir.is_some() {
        &icons::CLOUD
    } else {
        &icons::LAPTOP
    };
    let mut line = footer_button(t, "storage", "Where tables are kept", glyph, place, t.muted);
    if let Some(trouble) = &app.link.trouble {
        line = line.help(trouble.clone()).child(
            text(trouble.clone())
                .font(font(12.0, 400.0))
                .color(t.danger)
                .truncate()
                .grow(1.0)
                .min_w(0.0),
        );
    }
    line.on_press(|s: &mut App, tx: &mut Tx| {
        tx.popup_menu(s.place_menu(), "storage", |s: &mut App, id, tx| {
            if let Some(id) = id {
                s.pick_place(id, tx);
            }
        });
    })
}

/// The fill of the open table's row in the list.
fn selected_fill(t: &Theme) -> Color {
    t.accent.alpha(if t.dark { 0.28 } else { 0.18 })
}

/// Lets a table that is dragged here into a folder, or out of the one it's in.
fn target(app: &App, t: &Theme, e: El, name: Option<&str>) -> El {
    let key = name.unwrap_or_default().to_string();
    let to = name.map(str::to_string);
    let over = app.folders.over.as_ref() == Some(&key);
    let e = e
        .radius(t.r(8.0))
        .on_payload_hover(move |s: &mut App, h: &PayloadHover, _: &mut Tx| {
            if h.left() {
                if s.folders.over.as_ref() == Some(&key) {
                    s.folders.over = None;
                }
            } else {
                s.folders.over = Some(key.clone());
            }
        })
        .on_payload_drop_as(move |s: &mut App, d: &Dragged, _, _: &mut Tx| {
            s.move_to(&d.0, to.as_deref());
        });
    if over {
        e.fill(t.accent.alpha(0.12))
    } else {
        e
    }
}

/// A folder in the list, with its tables under it while it's open.
fn folder(app: &App, t: &Theme, g: &Group, today: f64) -> El {
    let closed = app.folders.is_closed(&g.name);
    let name: Rc<str> = g.name.as_str().into();
    let (press, menu) = (name.clone(), name.clone());
    let naming = app.folders.naming.as_ref().filter(|(n, _)| *n == g.name);
    let title = match naming {
        Some((_, text)) => text_input(text, font(13.0, 600.0))
            .key(NAME)
            .label("Folder name")
            .single_line()
            .color(t.text)
            .caret(t.accent, t.accent.alpha(0.25))
            .align_y(Align::Center)
            .no_focus_ring()
            .radius(t.r(4.0))
            .fill(t.field)
            .px(4.0)
            .h(22.0)
            .on_edit(|s: &mut App| {
                let naming = s.folders.naming.get_or_insert_with(Default::default);
                &mut naming.1
            })
            .on_input_key(|s: &mut App, ev, tx: &mut Tx| {
                match ev.key {
                    Key::Escape => s.named_folder(false),
                    Key::Enter => s.named_folder(true),
                    _ => return false,
                }
                tx.blur();
                true
            })
            .on_focus_change(|s: &mut App, on, _: &mut Tx| {
                if !on {
                    s.named_folder(true);
                }
            }),
        None => text(g.name.clone())
            .font(font(13.0, 600.0))
            .color(t.text)
            .truncate(),
    };
    let mut head = row()
        .key("head")
        .role("button")
        .label(format!("{}, folder", g.name))
        .focusable(true)
        .w_full()
        .h(28.0)
        .px(6.0)
        .gap(5.0)
        .items_center()
        .radius(t.r(8.0))
        .hover(t.hover)
        .child(
            icon(
                if closed {
                    &icons::AHEAD
                } else {
                    &icons::CHEVRON
                },
                13.0,
            )
            .color(t.muted),
        )
        .child(icon(&icons::FOLDER, 15.0).color(t.muted))
        .child(title.grow(1.0).min_w(0.0));
    if closed {
        let count = text(g.docs.len().to_string()).font(font(12.0, 400.0));
        head = head.child(count.color(t.muted).pr(4.0));
    }
    let head = head
        .on_press(move |s: &mut App| s.fold(&press))
        .on_secondary_press(move |_: &mut App, at: PointerPress, tx: &mut Tx| {
            let items = PopupMenu::new()
                .item(PopupItem::new("rename", "Rename"))
                .separator()
                .item(PopupItem::new("remove", "Remove Folder, Keep Its Tables"));
            let name = menu.clone();
            tx.popup_menu(items, at, move |s: &mut App, picked, tx| match picked {
                Some("rename") => s.name_folder(&name, tx),
                Some("remove") => s.remove_folder(&name),
                _ => {}
            });
        });
    let inside = (g.docs.iter())
        .filter(|_| !closed)
        .filter_map(|id| app.docs.iter().find(|d| d.id == *id))
        .map(|d| entry(app, t, d, true, today));
    let all = col()
        .key(format!("folder-{}", g.name))
        .w_full()
        .gap(1.0)
        .child(head)
        .children(inside);
    target(app, t, all, Some(&g.name))
}

/// Where a table in the list can go.
fn entry_menu(app: &App, d: &Doc) -> PopupMenu {
    let now = app.folders.of(&d.id).map(|g| g.name.as_str());
    let others = (app.folders.all.iter())
        .filter(|g| Some(g.name.as_str()) != now)
        .map(|g| PopupItem::new(format!("to:{}", g.name), g.name.clone()));
    let mut to = PopupMenu::new().items(others);
    if app.folders.all.len() > usize::from(now.is_some()) {
        to = to.separator();
    }
    let mut m = PopupMenu::new().submenu(
        "Move to Folder",
        to.item(PopupItem::new("new-folder", "New Folder")),
    );
    if now.is_some() {
        m = m.item(PopupItem::new("take-out", "Take Out of Folder"));
    }
    m = m.separator();
    if !d.is_file() {
        return m
            .item(PopupItem::new("duplicate", "Duplicate"))
            .separator()
            .item(PopupItem::new("delete", "Delete").destructive(true));
    }
    m = m.item(PopupItem::new("duplicate", "Copy into Tables"));
    // A file in a folder is listed for as long as it's in there.
    if now.is_none() {
        m = m.separator().item(PopupItem::new("delete", "Close File"));
    }
    m
}

/// A table in the list. Under a folder it's a single line.
fn entry(app: &App, t: &Theme, d: &Doc, inside: bool, today: f64) -> El {
    let open = d.id == app.doc().id;
    let title = app.label_of(d);
    let (id, menu_id) = (d.id.clone(), d.id.clone());
    let is_file = d.is_file();
    let mut preview = preview(app, d, open);
    #[cfg(not(target_arch = "wasm32"))]
    let whole = d.file.as_ref().map(|f| crate::open::tilde(&f.path));
    #[cfg(target_arch = "wasm32")]
    let whole: Option<String> = None;
    if is_file && title != d.title {
        // Under a title, which file it is says more than where it is.
        preview = d.title.clone();
    }
    if let Some(g) = app.folders.of(&d.id) {
        preview = g.name.clone();
    }
    let shape = if inside { row() } else { col() };
    let e = shape
        .key(format!("table-{}", d.id))
        .role("button")
        .label(format!("{title}, {preview}"))
        .focusable(true)
        .w_full()
        .radius(t.r(8.0))
        .drag_payload(Dragged(d.id.clone()))
        .drag_preview_label(title.clone())
        .on_payload_drag_end(|s: &mut App, _, _: &mut Tx| s.folders.over = None)
        .on_press(move |s: &mut App, tx: &mut Tx| {
            if s.swipe.is_open(&id) {
                s.swipe.close();
            } else {
                s.select_doc(&id, tx);
            }
        })
        .on_secondary_press(move |s: &mut App, at: PointerPress, tx: &mut Tx| {
            let id = menu_id.clone();
            let Some(d) = s.docs.iter().find(|d| d.id == id) else {
                return;
            };
            let menu = entry_menu(s, d);
            tx.popup_menu(menu, at, move |s: &mut App, picked, tx| match picked {
                Some("duplicate") => s.duplicate_doc(&id, tx),
                Some("delete") => s.delete_doc(&id, tx),
                Some("new-folder") => s.new_folder(&id, tx),
                Some("take-out") => s.move_to(&id, None),
                Some(to) => {
                    if let Some(name) = to.strip_prefix("to:") {
                        s.move_to(&id, Some(name));
                    }
                }
                None => {}
            });
        });
    let e = match whole {
        Some(path) => e.help(path),
        None => e,
    };
    let ink = match &t.desktop {
        Some(d) if open => d.accent_on(d.chosen()).color(),
        _ => t.text,
    };
    let e = if inside {
        e.h(28.0).pl(24.0).pr(10.0).items_center().child(
            text(title)
                .font(font(13.0, if open { 600.0 } else { 400.0 }))
                .color(ink)
                .truncate()
                .grow(1.0)
                .min_w(0.0),
        )
    } else {
        e.px(10.0)
            .py(8.0)
            .gap(2.0)
            .child({
                let name = text(title).font(font(13.0, 600.0)).color(ink).truncate();
                if is_file {
                    row()
                        .w_full()
                        .gap(6.0)
                        .items_center()
                        .child(icon(&icons::TABLE, 14.0).color(ink.alpha(0.7)))
                        .child(name.grow(1.0).min_w(0.0))
                } else {
                    name
                }
            })
            .child(
                row()
                    .w_full()
                    .gap(6.0)
                    .child(
                        text(when(d.modified, today))
                            .font(font(12.0, 400.0))
                            .color(t.text),
                    )
                    .child(
                        text(preview)
                            .font(font(12.0, 400.0))
                            .color(if open { t.secondary } else { t.muted })
                            .truncate()
                            .grow(1.0),
                    ),
            )
    };
    let e = if let Some(d) = t.desktop.filter(|_| open) {
        e.fill(d.chosen().color())
    } else if open {
        e.fill(selected_fill(t))
    } else {
        e.hover(t.hover)
    };
    if inside {
        return e;
    }
    swipeable(app, t, d, e)
}

/// What can be done to a deleted table, from its menu or its swipe.
fn deleted_menu() -> PopupMenu {
    PopupMenu::new()
        .item(PopupItem::new("recover", "Recover"))
        .separator()
        .item(PopupItem::new("purge", "Delete Permanently").destructive(true))
}

fn deleted_pick(s: &mut App, id: &str, picked: Option<&str>, tx: &mut Tx) {
    match picked {
        Some("recover") => s.restore(id, tx),
        Some("purge") => purge_asking(s, id, tx),
        _ => {}
    }
}

/// Deletes a deleted table for good once the person says so, as Notes asks. A Linux desktop may
/// have nothing to show an alert with, so there the window asks, in a menu.
#[cfg(target_os = "linux")]
fn purge_asking(_: &mut App, id: &str, tx: &mut Tx) {
    let menu = PopupMenu::new()
        .item(PopupItem::new("purge-now", "Delete Now, It Can’t Be Undone").destructive(true))
        .separator()
        .item(PopupItem::new("cancel", "Cancel"));
    let id = id.to_string();
    tx.popup_menu(
        menu,
        format!("table-{id}"),
        move |s: &mut App, picked, tx| {
            if picked == Some("purge-now") {
                s.purge(&id, tx);
            }
        },
    );
}

/// Deletes a deleted table for good once the person says so, as Notes asks. Where there is no
/// native alert to ask with, as in tests and browsers, it deletes straight away.
#[cfg(not(target_os = "linux"))]
fn purge_asking(s: &mut App, id: &str, tx: &mut Tx) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let answer =
            rune::MessageDialog::new("Are you sure you want to delete the table permanently?")
                .detail("You cannot undo this action.")
                .button(rune::MessageButton::default_action("Delete"))
                .button(rune::MessageButton::cancel("Cancel"))
                .try_show();
        if answer.is_supported() && answer.clicked() != Some(0) {
            return;
        }
    }
    s.purge(id, tx);
}

/// Above the deleted tables: what they are, and how long they're kept.
fn deleted_head(t: &Theme) -> El {
    col()
        .w_full()
        .px(2.0 * LIST_PAD)
        .pt(2.0)
        .pb(8.0)
        .gap(2.0)
        .child(
            text("Recently Deleted")
                .font(font(15.0, 600.0))
                .color(t.text),
        )
        .child(
            text("Deleted for good after 30 days.")
                .font(font(12.0, 400.0))
                .color(t.muted)
                .wrap(),
        )
}

/// A deleted table in the list, with how long it has left.
fn deleted_entry(app: &App, t: &Theme, d: &Doc, left_ms: i64) -> El {
    let title = if d.title.is_empty() {
        "Untitled"
    } else {
        d.title.as_str()
    };
    let days = (left_ms.max(0) + 86_399_999) / 86_400_000;
    let left = if days == 1 {
        "1 day left".into()
    } else {
        format!("{days} days left")
    };
    let preview = preview(app, d, false);
    let (id, menu_id, key) = (d.id.clone(), d.id.clone(), format!("table-{}", d.id));
    let e = col()
        .key(key.clone())
        .role("button")
        .label(format!("{title}, {left}, {preview}"))
        .focusable(true)
        .w_full()
        .px(10.0)
        .py(8.0)
        .gap(2.0)
        .radius(t.r(8.0))
        .hover(t.hover)
        .on_press(move |s: &mut App, tx: &mut Tx| {
            if s.swipe.is_open(&id) {
                s.swipe.close();
                return;
            }
            let id = id.clone();
            tx.popup_menu(
                deleted_menu(),
                key.clone(),
                move |s: &mut App, picked, tx| {
                    deleted_pick(s, &id, picked, tx);
                },
            );
        })
        .on_secondary_press(move |_: &mut App, at: PointerPress, tx: &mut Tx| {
            let id = menu_id.clone();
            tx.popup_menu(deleted_menu(), at, move |s: &mut App, picked, tx| {
                deleted_pick(s, &id, picked, tx);
            });
        })
        .child(text(title).font(font(13.0, 600.0)).color(t.text).truncate())
        .child(
            row()
                .w_full()
                .gap(6.0)
                .child(text(left).font(font(12.0, 400.0)).color(t.text))
                .child(
                    text(preview)
                        .font(font(12.0, 400.0))
                        .color(t.muted)
                        .truncate()
                        .grow(1.0),
                ),
        );
    swipeable(app, t, d, e)
}

/// A row in the list with buttons waiting at its right edge, which a swipe to the left uncovers
/// in place, as in Notes. Past them Delete stretches, and in the list of tables a long swipe
/// deletes: the other button dims and the trash slides to Delete's left end to say so.
fn swipeable(app: &App, t: &Theme, d: &Doc, row_el: El) -> El {
    let deleted = app.showing_deleted;
    let x = app.swipe.offset(&d.id);
    let shown = app.swipe.is_open(&d.id);
    let armed = app.swipe.is_armed(&d.id);
    let uncovered = (-x).max(0.0);
    let delete_w = (uncovered - swipe::BUTTON_W).max(swipe::BUTTON_W);
    // Delete sits against the right edge, and the other button left of it.
    let button = |name: &str, glyph, face: u32, act: fn(&mut App, &str, &mut Tx)| {
        let id = d.id.clone();
        let (w, from) = match name {
            "Delete" | "Close" => (delete_w, 0.0),
            _ => (swipe::BUTTON_W, swipe::BUTTON_W),
        };
        // A circle grows and fades in as the row slides off its place.
        let grown = ((uncovered - from - 8.0) / (swipe::BUTTON_W - 16.0)).clamp(0.0, 1.0);
        let pill = w - swipe::BUTTON_W + swipe::CIRCLE;
        let mut face = row()
            .key(format!("{name}-{id}"))
            .role("button")
            .label(name.to_string())
            .help(name.to_string())
            .w(pill)
            .h(swipe::CIRCLE)
            .items_center()
            .radius(t.r(swipe::CIRCLE / 2.0))
            .fill(Color::srgb(face))
            .press(Color::srgba(0x0000_0026))
            .scale(grown)
            .opacity(grown)
            .child(icon(glyph, 16.0).color(Color::srgb(0xFF_FFFF)))
            .on_press(move |s: &mut App, tx: &mut Tx| act(s, &id, tx));
        // The glyph sits where it would in a circle at the pill's left end once armed.
        face = face.pl(if armed && from == 0.0 {
            (swipe::CIRCLE - 16.0) / 2.0
        } else {
            (pill - 16.0) / 2.0
        });
        if armed && from > 0.0 {
            face = face.opacity(grown * 0.5);
        }
        row().w(w).h_full().center().child(face)
    };
    let (first, last) = if deleted {
        (
            button("Recover", &icons::RECOVER, 0x00_7AFF, App::restore),
            button("Delete", &icons::TRASH, 0xFF_3B30, purge_asking),
        )
    } else {
        (
            button("Duplicate", &icons::COPY, 0x8E_8E93, App::duplicate_doc),
            if d.is_file() {
                button("Close", &icons::CLOSE, 0xFF_9500, App::delete_doc)
            } else {
                button("Delete", &icons::TRASH, 0xFF_3B30, App::delete_doc)
            },
        )
    };
    // The buttons keep their places against the right edge, cut to what the row has uncovered.
    let tray_w = swipe::BUTTON_W + delete_w;
    let tray = row()
        .absolute(uncovered - tray_w, 0.0)
        .w(tray_w)
        .h_full()
        .child(first)
        .child(last);
    let mut buttons = el()
        .absolute(ENTRY_W - uncovered, 0.0)
        .w(uncovered)
        .h_full()
        .clip_soft(0.0)
        .child(tray);
    if !shown {
        buttons = buttons.a11y_hidden();
    }
    let id = d.id.clone();
    el().key(format!("row-of-{}", d.id))
        .w_full()
        .clip_soft(0.0)
        .on_wheel(move |s: &mut App, ev, tx| s.swipe_wheel(&id, !deleted, ev, tx))
        .child(row_el.offset(x, 0.0))
        .child(buttons)
}

/// The first words in a table, under its title in the list.
fn preview(app: &App, d: &Doc, open: bool) -> String {
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(f) = &d.file {
        return crate::open::place(&f.path);
    }
    let words = grid_words(app, d, open);
    if words.is_empty() {
        "Empty table".into()
    } else {
        words.join(", ")
    }
}

/// What the first cells of column A show, formulas included.
fn grid_words(app: &App, d: &Doc, open: bool) -> Vec<String> {
    let sheet = &d.sheet;
    let first = u32::from(sheet.header);
    let cells: Vec<Pos> = (first..sheet.used().1.min(first + 8))
        .map(|r| Pos::new(0, r))
        .collect();
    // Only the open table has results; another needs its own only when formulas fill column A.
    let own;
    let calc = if open {
        Some(&app.calc)
    } else if cells
        .iter()
        .any(|p| sheet.cell(*p).is_some_and(Cell::is_formula))
    {
        own = {
            let mut c = Calc::default();
            c.run(sheet, now_serial());
            c
        };
        Some(&own)
    } else {
        None
    };
    cells
        .into_iter()
        .map(|p| calc.map_or_else(|| sheet.input(p).to_string(), |c| c.display(sheet, p)))
        .filter(|s| !s.trim().is_empty())
        .take(3)
        .collect()
}

fn local_serial(ms: i64) -> f64 {
    let l = LocalTime::at(ms);
    date::serial(i64::from(l.year), i64::from(l.month), i64::from(l.day))
}

fn today() -> f64 {
    local_serial(now_ms())
}

/// The time today, then Yesterday, the weekday, and the date, as Notes dates its list.
fn when(ms: i64, today: f64) -> String {
    let day = local_serial(ms);
    let style = locale::current();
    match (today - day) as i64 {
        ..=0 => {
            let l = LocalTime::at(ms);
            if style.clock24 {
                return format!("{:02}:{:02}", l.hour, l.minute);
            }
            format!(
                "{}:{:02} {}",
                (l.hour + 11) % 12 + 1,
                l.minute,
                if l.hour < 12 { "AM" } else { "PM" }
            )
        }
        1 => "Yesterday".into(),
        2..=6 => date::pattern(day, "dddd").unwrap_or_default(),
        _ => {
            let look = match style.dates {
                Dates::Iso => "yyyy-mm-dd",
                Dates::Dots => "d.m.yy",
                _ if style.month_first => "m/d/yy",
                _ => "d/m/yy",
            };
            date::pattern(day, look).unwrap_or_default()
        }
    }
}

// The toolbar

fn toolbar(app: &App, t: &Theme, lights: f32) -> El {
    let style = app.style();
    let computed = app.calc.values().get(&app.shown_cell());
    let align = style.align.or(computed.map(|c| match c.value {
        Value::Num(_) | Value::Money(..) => HAlign::Right,
        Value::Bool(_) | Value::Err(_) => HAlign::Center,
        _ => HAlign::Left,
    }));
    let mut left = row().grow(1.0).min_w(0.0).items_center().gap(8.0);
    if !app.sidebar {
        left = left.child(
            icon_button(t, "show-sidebar", "Show Sidebar", &icons::SIDEBAR, false)
                .on_press(command("sidebar")),
        );
    }
    if app.doc().is_file() {
        // A file's name is its own.
        left = left.child(
            row()
                .h(28.0)
                .px(6.0)
                .gap(8.0)
                .items_center()
                .min_w(0.0)
                .child(icon(&icons::TABLE, 16.0).color(t.accent))
                .child(
                    text(app.doc().title.clone())
                        .key("title")
                        .label("File")
                        .font(font(15.0, 600.0))
                        .color(t.text)
                        .truncate()
                        .min_w(0.0),
                ),
        );
    } else {
        // The title hugs the name, as Contacts does, so the empty toolbar beside it drags the window.
        // A field fit to its text leaves no room for the caret after the last letter and scrolls
        // the name aside to make some, so a hidden copy of the name, or of the placeholder when
        // it's empty, one caret wider, sets the width instead.
        let shown_title = if app.title.text.is_empty() {
            "Untitled"
        } else {
            app.title.text.as_str()
        };
        let title_width = text(shown_title)
            .font(font(15.0, 600.0))
            .truncate()
            .color(Color::TRANSPARENT)
            .pl(6.0)
            .pr(6.0 + 2.0)
            .h(0.0)
            .a11y_hidden();
        // When the tools need the room, the name gives way to them, as a Mac window's title does:
        // out of editing, a copy cut short with "…" covers the field, whose own text can only clip.
        let editing = app.title.focused;
        let ink = |c: Color| if editing { c } else { Color::TRANSPARENT };
        let cut_title = (!editing).then(|| {
            text(shown_title)
                .font(font(15.0, 600.0))
                .truncate()
                .color(if app.title.text.is_empty() {
                    t.faint
                } else {
                    t.text
                })
                .align_y(Align::Center)
                .absolute(0.0, 0.0)
                .w_full()
                .h(28.0)
                .px(6.0)
                .inert()
                .a11y_hidden()
        });
        left = left.child(
            col()
                .shrink()
                .min_w(0.0)
                .max_w(320.0)
                .child(title_width)
                .child(
                    text_input(&app.title, font(15.0, 600.0))
                        .key("title")
                        .label("Table name")
                        .placeholder("Untitled", ink(t.faint))
                        .single_line()
                        .color(ink(t.text))
                        .caret(t.accent, t.accent.alpha(0.25))
                        .align_y(Align::Center)
                        .no_focus_ring()
                        .h(28.0)
                        .px(6.0)
                        .radius(t.r(6.0))
                        .hover(t.hover)
                        .w_full()
                        // The click that starts a rename selects the whole name, as in Finder and Pages, so
                        // typing replaces it; once editing, clicks place the caret.
                        .select_all_on_focus(true)
                        .on_input_press(|s: &mut App, _, tx| {
                            if s.title.focused {
                                return false;
                            }
                            tx.focus("title", false);
                            true
                        })
                        .on_edit(|s: &mut App| &mut s.title)
                        .on_submit(|s: &mut App, tx| {
                            s.rename(tx);
                            tx.blur();
                        })
                        .on_focus_change(|s: &mut App, on, tx| {
                            if !on {
                                s.rename(tx);
                            }
                        }),
                )
                .children(cut_title),
        );
    }

    let format_name = match app.shown_format() {
        Format::Auto => "Automatic",
        Format::Number => "Number",
        Format::Currency => "Currency",
        Format::Percent => "Percent",
        Format::Date => "Date",
        Format::DateTime => "Date and Time",
        Format::Text => "Plain Text",
    };
    // An amount says what it's in.
    let money = computed.and_then(|c| c.value.currency());
    let format_name = match (&money, app.shown_format()) {
        (Some(cur), Format::Currency) => cur.code(),
        _ => format_name,
    };
    let format = button(t, "format", "Number Format")
        .pl(10.0)
        .pr(5.0)
        .gap(2.0)
        .child(text(format_name).font(font(13.0, 500.0)).color(t.muted))
        .child(icon(&icons::CHEVRON, 14.0).color(t.muted))
        .on_press(|s: &mut App, tx: &mut Tx| open_menu(tx, actions::format_menu(s), "format"));
    let align_button = |key: &'static str, label: &str, glyph, a| {
        icon_button(t, key, label, glyph, align == Some(a)).on_press(command(key))
    };
    let swatch_button = |key: &'static str, label: &str, glyph, p: Popover, tint: Color| {
        button(t, key, label)
            .child(
                col()
                    .items_center()
                    .gap(1.0)
                    .child(icon(glyph, 15.0).color(t.muted))
                    .child(el().size(14.0, 3.0).radius(t.r(1.5)).fill(tint)),
            )
            .on_press(move |s: &mut App| {
                s.popover = (s.popover != Some(p)).then_some(p);
            })
    };
    let gap = || el().w(10.0);
    row()
        .key("toolbar")
        .role("toolbar")
        .label("Formatting")
        .w_full()
        .h(BAR_H)
        .items_center()
        .gap(12.0)
        .pl(if lights > 0.0 { lights + 8.0 } else { 12.0 })
        .pr(12.0)
        .window_drag()
        .child(left)
        .child(
            // These follow the selection, so they change with it rather than after it.
            row()
                .instant_changes()
                .motion(Spring::NONE)
                .items_center()
                .gap(2.0)
                .child(format)
                .child(gap())
                .child(
                    icon_button(t, "bold", "Bold", &icons::BOLD, style.bold)
                        .on_press(command("bold")),
                )
                .child(
                    icon_button(t, "italic", "Italic", &icons::ITALIC, style.italic)
                        .on_press(command("italic")),
                )
                .child(swatch_button(
                    "text-color",
                    "Text Color",
                    &icons::LETTER,
                    Popover::TextColor,
                    style.color.map_or(t.text, |c| t.ink(c)),
                ))
                .child(swatch_button(
                    "fill-color",
                    "Fill Color",
                    &icons::BUCKET,
                    Popover::Fill,
                    style
                        .fill
                        .map_or(t.press, |c| t.fill(c).mix(t.ink(c), 0.35)),
                ))
                .child(gap())
                .child(align_button(
                    "left",
                    "Align Left",
                    &icons::LEFT,
                    HAlign::Left,
                ))
                .child(align_button(
                    "center",
                    "Align Center",
                    &icons::CENTER,
                    HAlign::Center,
                ))
                .child(align_button(
                    "right",
                    "Align Right",
                    &icons::RIGHT,
                    HAlign::Right,
                ))
                .child(gap())
                .child(
                    icon_button(t, "total", "Insert Total", &icons::SUM, false).on_press(
                        |_: &mut App, tx: &mut Tx| open_menu(tx, actions::total_menu(), "total"),
                    ),
                )
                .child(
                    icon_button(t, "more", "More", &icons::MORE, false).on_press(
                        |s: &mut App, tx: &mut Tx| open_menu(tx, actions::more_menu(s), "more"),
                    ),
                ),
        )
}

fn formula_bar(app: &App, t: &Theme, hair: f32) -> El {
    let sel = app.sel();
    let r = sel.rect();
    let sheet = app.sheet();
    let name = if r.is_single() {
        sel.active.to_string()
    } else if r.rows() == sheet.rows() && r.cols() == sheet.cols() {
        "All".into()
    } else if r.rows() == sheet.rows() {
        format!(
            "{}:{}",
            crate::engine::col_name(r.min.col),
            crate::engine::col_name(r.max.col)
        )
    } else if r.cols() == sheet.cols() {
        format!("{}:{}", r.min.row + 1, r.max.row + 1)
    } else {
        r.to_string()
    };
    let style = font(13.0, 400.0);
    let editing_here = app.editing.as_ref().is_some_and(|e| e.place == Place::Bar);
    let input = if editing_here {
        text_input(&app.input, style)
            .key(Place::Bar.key())
            .label("Formula")
            .single_line()
            .color(t.text)
            .caret(t.accent, t.accent.alpha(0.25))
            .align_y(Align::Center)
            .no_focus_ring()
            .on_edit(|s: &mut App| &mut s.input)
            .on_input_key(App::edit_key)
    } else {
        let shown = if app.editing.is_some() {
            app.input.text.clone()
        } else if let Some(from) = app.calc.spilled_from(sel.active) {
            sheet.input(from).to_string()
        } else {
            value::untyped(sheet.input(sel.active), &locale::current())
        };
        let own = app.editing.is_some() || app.calc.spilled_from(sel.active).is_none();
        text(shown)
            .key("bar")
            .label("Formula")
            .color(if own { t.text } else { t.muted })
            .font(style)
            .align_y(Align::Center)
            .truncate_fade()
            .cursor(rune::Cursor::Text)
            .on_press(|s: &mut App, tx: &mut Tx| {
                if let Some(e) = &mut s.editing {
                    e.place = Place::Bar;
                    e.fresh = false;
                    tx.focus(Place::Bar.key(), false);
                } else {
                    s.begin_edit(Place::Bar, None, tx);
                }
            })
    };
    let error = match app.calc.values().get(&sel.active).map(|c| &c.value) {
        Some(Value::Err(e)) if app.editing.is_none() => Some(e.explain()),
        _ => None,
    };
    let mut bar = row()
        .w_full()
        .h(32.0)
        .items_center()
        .child(
            text(name)
                .key("cell-name")
                .font(font(12.0, 500.0))
                .color(t.muted)
                .align(Align::Center)
                .align_y(Align::Center)
                .w(76.0)
                .truncate(),
        )
        .child(el().w(hair).h(16.0).fill(t.edge))
        .child(input.grow(1.0).min_w(0.0).h_full().px(10.0));
    if let Some(e) = error {
        bar = bar.child(
            text(e)
                .key("error")
                .font(font(12.0, 400.0))
                .color(t.danger)
                .pr(14.0),
        );
    }
    col()
        .w_full()
        .child(el().w_full().h(hair).fill(t.edge))
        .child(bar)
        .child(el().w_full().h(hair).fill(t.edge))
        .instant_changes()
}

// Floating over the window

fn panel(t: &Theme) -> El {
    if let Some(d) = &t.desktop {
        return el()
            .fill(t.panel)
            .radius(t.r(10.0))
            .border(2.0, d.border.color());
    }
    el().fill(t.panel)
        .radius(t.r(10.0))
        .border(
            if t.dark { 1.0 } else { 0.5 },
            if t.dark {
                t.edge
            } else {
                Color::srgba(0x0000_001F)
            },
        )
        .shadow(8.0, 28.0, t.shadow)
}

/// What the selected numbers come to.
fn summary(app: &App, t: &Theme) -> Option<El> {
    let r = app.sel().rect();
    if r.is_single() || app.editing.is_some() {
        return None;
    }
    #[cfg(not(target_arch = "wasm32"))]
    let r = app.counted(r);
    let s = app.calc.summary(r);
    if s.filled < 2 {
        return None;
    }
    let shown = |n: f64, cur| {
        // Adding up leaves crumbs such as 0.30000000000000004.
        value::display(&Value::amount(n, cur), s.format, None)
    };
    let mut sums: Vec<(Cow<str>, String)> = Vec::new();
    let mut parts: Vec<(Cow<str>, String)> = Vec::new();
    #[cfg_attr(target_arch = "wasm32", allow(unused_mut))]
    let mut note: Option<(Cow<str>, String)> = None;
    if s.numbers > 1 && !matches!(s.format, Format::Date | Format::DateTime) {
        for (i, (cur, sum)) in s.sums.iter().enumerate() {
            sums.push((if i == 0 { "Sum" } else { "" }.into(), shown(*sum, *cur)));
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let to = app.currency();
            let plain = s.sums.iter().any(|(cur, _)| cur.is_none());
            if !plain && s.sums.iter().any(|(cur, _)| *cur != Some(to)) {
                let (on, how) = app.rate_day();
                if let Some(total) = app.calc.total_in(r, to, on) {
                    let total = Value::Money(total, to);
                    parts.push(("≈".into(), value::display(&total, Format::Currency, None)));
                    note = Some((how.into(), String::new()));
                } else {
                    parts.push((format!("not every rate to {to}").into(), String::new()));
                }
            }
        }
        if let [(cur, sum)] = s.sums[..] {
            let mean = sum / s.numbers as f64;
            let mean = if s.format == Format::Auto && cur.is_none() {
                value::general(value::round_half_up(mean, 2), 12)
            } else {
                shown(mean, cur)
            };
            parts.push(("Average".into(), mean));
        }
    }
    parts.push((
        "Count".into(),
        locale::current().number(&s.filled.to_string()),
    ));
    // A narrow window has no room for every currency, and then none for the day of the rates.
    let room = app.viewport[2] - 36.0;
    let fits = |most: usize, noted: bool| {
        let mut all: Vec<_> = sums.iter().take(most).cloned().collect();
        if sums.len() > most {
            all.push(("".into(), format!("+{} more", sums.len() - most)));
        }
        let after = parts.len().min(usize::from(note.is_some()));
        all.extend_from_slice(&parts[..after]);
        all.extend(note.clone().filter(|_| noted));
        all.extend_from_slice(&parts[after..]);
        let letters: usize = all
            .iter()
            .map(|(name, v)| name.chars().count() + v.chars().count())
            .sum();
        let wide = 28.0 + letters as f32 * 7.4 + all.len() as f32 * 21.0;
        (wide <= room).then_some(all)
    };
    let all = [(4, true), (3, true), (2, true), (2, false), (1, false)]
        .into_iter()
        .find_map(|(most, noted)| fits(most, noted))
        .unwrap_or(parts);
    let pairs = all.into_iter().map(|(name, v)| {
        let name = (!name.is_empty()).then(|| {
            text(name.into_owned())
                .font(font(12.0, 400.0))
                .color(t.muted)
        });
        let v = (!v.is_empty()).then(|| text(v).font(font(12.0, 600.0)).color(t.text));
        row().gap(5.0).children(name).children(v)
    });
    Some(
        panel(t)
            .key("summary")
            .role("status")
            .label("Selection totals")
            .anchored(grid::SCROLLER, Side::Bottom, Align::End, -46.0)
            .mr(18.0)
            .h(32.0)
            .px(14.0)
            .gap(16.0)
            .items_center()
            .radius(t.r(16.0))
            .inert()
            .children(pairs),
    )
}

/// What went wrong with a file, until it's dismissed or goes right.
fn trouble(app: &App, t: &Theme) -> Option<El> {
    let what = app.trouble.as_ref()?;
    Some(
        row()
            .key("trouble")
            .role("alert")
            .label(what.clone())
            .w_full()
            .px(12.0)
            .py(7.0)
            .gap(8.0)
            .items_center()
            .fill(t.danger.alpha(0.12))
            .child(icon(&icons::WARN, 16.0).color(t.danger))
            .child(
                text(what.clone())
                    .font(font(12.0, 500.0))
                    .color(t.text)
                    .wrap()
                    .grow(1.0)
                    .min_w(0.0),
            )
            .child(
                el().key("dismiss")
                    .role("button")
                    .label("Dismiss")
                    .size(20.0, 20.0)
                    .center()
                    .radius(t.r(6.0))
                    .hover(t.hover)
                    .child(icon(&icons::CLOSE, 13.0).color(t.muted))
                    .on_press(|s: &mut App| s.trouble = None),
            ),
    )
}

/// The bar that looks for text in the table.
fn find_bar(app: &App, t: &Theme, hair: f32) -> Option<El> {
    let f = app.find.as_ref()?;
    let count = match (f.input.text.trim().is_empty(), f.hits.len()) {
        (true, _) => String::new(),
        (_, 0) => "Not found".into(),
        (_, n) => match f.place(app.sel().active) {
            Some(i) => format!("{i} of {n}"),
            None => format!("{n} found"),
        },
    };
    let step = |key: &'static str, label: &str, glyph| {
        icon_button(t, key, label, glyph, false).on_press(command(key))
    };
    let bar = row()
        .w_full()
        .h(36.0)
        .px(12.0)
        .gap(6.0)
        .items_center()
        .child(icon(&icons::SEARCH, 15.0).color(t.muted))
        .child(
            text_input(&f.input, font(13.0, 400.0))
                .key(crate::find::FIELD)
                .label("Find in table")
                .placeholder("Find in table", t.faint)
                .single_line()
                .color(t.text)
                .caret(t.accent, t.accent.alpha(0.25))
                .align_y(Align::Center)
                .no_focus_ring()
                .grow(1.0)
                .h_full()
                .on_edit(|s: &mut App| &mut s.find.get_or_insert_default().input)
                .on_input_key(|s: &mut App, ev, tx| {
                    match &ev.key {
                        Key::Escape => s.close_find(tx),
                        Key::Enter => s.find_next(ev.mods.shift, tx),
                        _ => return false,
                    }
                    true
                }),
        )
        .child(
            text(count)
                .key("found")
                .font(font(12.0, 400.0))
                .color(t.muted),
        )
        .child(step("find-back", "Previous", &icons::UP))
        .child(step("find-next", "Next", &icons::CHEVRON))
        .child(
            icon_button(t, "find-close", "Close", &icons::CLOSE, false)
                .on_press(|s: &mut App, tx: &mut Tx| s.close_find(tx)),
        );
    Some(
        col()
            .w_full()
            .child(bar)
            .child(el().w_full().h(hair).fill(t.edge)),
    )
}

/// What the cell being edited can be given.
fn choices(app: &App, t: &Theme, anchor: &str, picks: &[&str]) -> El {
    const MOST: usize = 10;
    let pick = app.editing.as_ref().map_or(0, |e| e.pick);
    let pick = pick.min(picks.len() - 1);
    let from = pick.saturating_sub(MOST - 1);
    let col_of = app.editing.as_ref().map_or(0, |e| e.pos.col);
    let badges = app.calc.top.badges.get(&col_of);
    let rows = (picks.iter().enumerate())
        .skip(from)
        .take(MOST)
        .map(|(i, c)| {
            let on = i == pick;
            let dot = badges.and_then(|b| b.get(&c.to_lowercase()));
            let choice = c.to_string();
            let e = row()
                .key(format!("choice-{c}"))
                .role("option")
                .label(c.to_string())
                .w_full()
                .h(26.0)
                .px(8.0)
                .gap(8.0)
                .items_center()
                .radius(t.r(6.0))
                .children(dot.map(|d| el().size(8.0, 8.0).radius(4.0).fill(t.mark(*d))))
                .child(
                    text(c.to_string())
                        .font(font(13.0, 400.0))
                        .color(if on { t.on_accent } else { t.text })
                        .truncate(),
                )
                .on_press(move |s: &mut App, tx: &mut Tx| s.pick(&choice, tx));
            if on {
                e.fill(t.accent)
            } else {
                e.hover(t.hover)
            }
        });
    let left = picks.len().saturating_sub(from + MOST);
    let more = (left > 0).then(|| {
        text(format!("and {left} more"))
            .font(font(11.0, 400.0))
            .color(t.muted)
            .px(8.0)
            .py(3.0)
    });
    panel(t)
        .key("choices")
        .role("listbox")
        .label("Pick from a list")
        .anchored(anchor, Side::Bottom, Align::Start, 4.0)
        .instant_changes()
        .child(col().w(180.0).padding(4.0).children(rows).children(more))
}

/// Function names that finish the word being typed, or the arguments of the one being filled in.
fn assist(app: &App, t: &Theme) -> Option<El> {
    let place = app.editing.as_ref()?.place;
    let anchor = if place == Place::Cell {
        "editor"
    } else {
        Place::Bar.key()
    };
    let picks = app.picks();
    if !picks.is_empty() {
        return Some(choices(app, t, anchor, &picks));
    }
    let options = app.completions();
    if options.is_empty() {
        let f = app.signature()?;
        return Some(
            panel(t)
                .key("signature")
                .anchored(anchor, Side::Bottom, Align::Start, 6.0)
                .inert()
                .px(10.0)
                .py(7.0)
                .radius(t.r(8.0))
                .instant_changes()
                .child(text(f.name).font(font(12.0, 600.0)).color(t.text))
                .child(
                    text(format!("({})", f.args))
                        .font(font(12.0, 400.0))
                        .color(t.muted),
                ),
        );
    }
    let pick = app.editing.as_ref()?.pick.min(options.len() - 1);
    let rows = options.into_iter().enumerate().map(|(i, f)| {
        let on = i == pick;
        let (ink, sub) = if on {
            (t.on_accent, t.on_accent.alpha(0.8))
        } else {
            (t.text, t.muted)
        };
        let e = row()
            .key(format!("fn-{}", f.name))
            .role("option")
            .label(f.name)
            .w_full()
            .h(26.0)
            .px(8.0)
            .gap(12.0)
            .items_center()
            .radius(t.r(6.0))
            .child(text(f.name).font(font(12.0, 600.0)).color(ink))
            .child(
                text(f.help)
                    .font(font(12.0, 400.0))
                    .color(sub)
                    .truncate()
                    .align(Align::End)
                    .grow(1.0),
            )
            .on_press(move |s: &mut App, tx: &mut Tx| s.complete(f, tx));
        if on {
            e.fill(t.accent)
        } else {
            e.hover(t.hover)
        }
    });
    Some(
        panel(t)
            .key("completions")
            .role("listbox")
            .label("Functions")
            .anchored(anchor, Side::Bottom, Align::Start, 6.0)
            .instant_changes()
            .child(col().w(340.0).padding(5.0).children(rows)),
    )
}

/// The apps that can be given Tables' tools, each with a button to do it.
#[cfg(unix)]
fn agents(app: &App, t: &Theme, hair: f32) -> El {
    let line = |s: String, color: Color| text(s).font(font(12.0, 400.0)).color(color).wrap();
    let mut list = col()
        .w(320.0)
        .padding(14.0)
        .gap(12.0)
        .child(
            col()
                .gap(3.0)
                .child(
                    text("Work on tables with AI")
                        .font(font(13.0, 600.0))
                        .color(t.text),
                )
                .child(line(
                    "Connected apps can create, read, and edit your tables.".into(),
                    t.muted,
                )),
        )
        .child(el().w_full().h(hair).fill(t.edge));
    if app.connect.agents.is_empty() {
        list = list.child(line(
            "Install the Claude or ChatGPT desktop app to connect it here.".into(),
            t.muted,
        ));
    }
    for agent in &app.connect.agents {
        let (kind, name) = (agent.kind, agent.kind.name());
        let on = agent.is_connected();
        let (status, ink) = match &agent.state {
            Err(why) => (why.clone(), t.danger),
            Ok(_) if agent.changed => (format!("Restart {name} to finish"), t.text),
            Ok(true) => ("Connected".into(), t.accent),
            Ok(false) => (kind.about().into(), t.muted),
        };
        let face = el().size(32.0, 32.0);
        let face = match &agent.icon {
            Some(image) => face.pixels(image.pixels()),
            None => face,
        };
        let verb = if on { "Disconnect" } else { "Connect" };
        let act = el()
            .key(format!("connect-{name}"))
            .role("button")
            .label(format!("{verb} {name}"))
            .focusable(true)
            .h(26.0)
            .px(11.0)
            .center()
            .radius(t.r(13.0))
            .fill(if on { t.field } else { t.accent })
            .press_scale(0.96)
            .child(
                text(verb)
                    .font(font(12.0, 500.0))
                    .color(if on { t.text } else { t.on_accent }),
            )
            .on_press(move |s: &mut App| s.connect.set(kind, !on));
        list = list.child(
            row()
                .w_full()
                .gap(10.0)
                .items_center()
                .child(face)
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(1.0)
                        .child(text(name).font(font(13.0, 500.0)).color(t.text))
                        .child(line(status, ink)),
                )
                .child(act),
        );
    }
    panel(t)
        .key("agents-panel")
        .role("dialog")
        .label("Connect Claude or ChatGPT")
        .anchored("agents", Side::Top, Align::Start, 6.0)
        .on_escape(|s: &mut App, _| s.popover = None)
        .child(list)
}

/// The active cell's colour of the kind a popover changes.
fn chosen(app: &App, p: Popover) -> Option<Tint> {
    let style = app.style();
    if p == Popover::Fill {
        style.fill
    } else {
        style.color
    }
}

fn palette(app: &App, t: &Theme, p: Popover) -> El {
    let panel = panel(t)
        .key("palette")
        .on_escape(|s: &mut App, _| s.popover = None);
    if p == Popover::Fill {
        return panel
            .label("Fill Color")
            .anchored("fill-color", Side::Bottom, Align::Center, 8.0)
            .instant_changes()
            .child(fills(app, t));
    }
    // One row: the default text colour first, then each colour, all as solid dots.
    let now = chosen(app, p);
    let dot = |tint: Option<Tint>| {
        let (name, ink) = tint.map_or(("Default".into(), t.text), |c| (c.name(), t.ink(c)));
        let e = el()
            .key(format!("tint-{name}"))
            .role("button")
            .label(name)
            .checked(now == tint)
            .focusable(true)
            .size(SWATCH, SWATCH)
            .center()
            .radius(t.r(SWATCH / 2.0))
            .fill(ink)
            .press_scale(0.92)
            .on_press(move |s: &mut App, tx: &mut Tx| s.tint(false, tint, tx));
        // Text colours are dark in light mode and light in dark, so the background stands out.
        if now == tint {
            chosen_ring(e, t, t.bg)
        } else {
            e.child(el())
        }
    };
    let all: Vec<Option<Tint>> = std::iter::once(None).chain(Tint::ALL.map(Some)).collect();
    panel
        .label("Text Color")
        .anchored("text-color", Side::Bottom, Align::Center, 8.0)
        .child(
            row()
                .padding(12.0)
                .gap(6.0)
                .children(all.into_iter().map(dot)),
        )
}

const SWATCH: f32 = 22.0;

/// Marks the chosen swatch with a ring that stands off it on the panel, so it shows on any colour.
fn chosen_ring(e: El, t: &Theme, check: Color) -> El {
    e.box_shadow(Shadow {
        spread: 4.0,
        color: t.accent,
        ..Shadow::default()
    })
    .box_shadow(Shadow {
        spread: 2.0,
        color: t.panel,
        ..Shadow::default()
    })
    .child(icon(&icons::CHECK, 12.0).color(check))
}

/// Every fill: a column for each colour, pale to deep.
fn fills(app: &App, t: &Theme) -> El {
    let now = app.style().fill;
    let dot = |tint: Option<Tint>| {
        let on = now == tint;
        let (name, face, edge) = match tint {
            // An empty cell, drawn as one.
            None => ("No Fill".to_string(), t.bg, t.text.alpha(0.18)),
            Some(c) => (c.fill_name(), t.fill(c), t.ink(c).alpha(0.18)),
        };
        let e = el()
            .key(format!(
                "tint-{}",
                tint.map_or("No Fill".into(), Tint::name)
            ))
            .role("button")
            .label(name)
            .checked(on)
            .focusable(true)
            .size(SWATCH, SWATCH)
            .center()
            .radius(SWATCH / 2.0)
            .fill(face)
            .border(1.0, edge)
            .press_scale(0.92)
            .on_press(move |s: &mut App, tx: &mut Tx| s.tint(true, tint, tx));
        if on {
            chosen_ring(e, t, t.text)
        } else {
            e.child(el())
        }
    };
    let all: Vec<Option<Tint>> = Tint::fills().collect();
    let rows = all
        .chunks(Tint::ALL.len())
        .map(|r| row().gap(6.0).children(r.iter().map(|c| dot(*c))));
    col().padding(12.0).gap(6.0).children(rows)
}
