//! The app as a person uses it: real keys and pointer events against a window with no screen.

use rune::prefs::Prefs;
use rune::{Env, GesturePhase, Key, KeyEvent, Mods, Runtime, WheelEvent};

use crate::app::App;
use crate::engine::look::{Card, Chart, ChartKind, Show};
use crate::engine::{Pos, Rect, Tint};
use crate::store::{self, Doc};

struct Window {
    rt: Runtime<App>,
}

fn pos(name: &str) -> Pos {
    let split = name.find(|c: char| c.is_ascii_digit()).unwrap();
    let col = name[..split]
        .bytes()
        .fold(0, |n, b| n * 26 + u32::from(b - b'A') + 1)
        - 1;
    Pos::new(col, name[split..].parse::<u32>().unwrap() - 1)
}

impl Window {
    fn open() -> Self {
        let app = crate::build(|| App::with(Prefs::memory()));
        let mut rt = app.headless_runtime((1180.0, 760.0), Env::new(false, 2.0));
        rt.use_clipboard(&rune::clipboard::memory());
        let mut w = Self { rt };
        w.frames(3);
        w
    }

    /// A window on a new, empty table.
    fn blank() -> Self {
        let mut w = Self::open();
        w.click("new");
        w
    }

    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.rt.frame(1.0 / 60.0);
        }
    }

    fn click(&mut self, key: &str) {
        self.rt.click(key);
        self.frames(2);
    }

    /// The middle of a cell in the window, whether or not it holds anything.
    fn at(&self, name: &str) -> (f32, f32) {
        let p = pos(name);
        let app = &self.rt.state;
        let [vx, vy, ..] = app.viewport;
        let [sx, sy] = app.scroll.get();
        let left: f32 = (0..p.col).map(|c| app.sheet().width(c)).sum();
        let x = vx + crate::grid::GUTTER + left + app.sheet().width(p.col) / 2.0 - sx;
        (
            x,
            vy + crate::grid::HEAD_H + (p.row as f32 + 0.5) * crate::grid::ROW_H - sy,
        )
    }

    fn click_cell(&mut self, name: &str) {
        self.drag(self.at(name), self.at(name));
    }

    fn drag(&mut self, from: (f32, f32), to: (f32, f32)) {
        self.rt.pointer_move(from.0, from.1);
        self.rt.pointer_down(from.0, from.1);
        self.frames(1);
        if from != to {
            for i in 1..=4 {
                let t = i as f32 / 4.0;
                self.rt
                    .pointer_move(from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t);
                self.frames(1);
            }
        }
        self.rt.pointer_up(to.0, to.1);
        // Long enough that the next press isn't a double click.
        self.frames(40);
    }

    /// A trackpad scroll over an element: fingers land, move by each step, and lift, then the
    /// system coasts. Browsers send only the movement.
    fn trackpad(&mut self, key: &str, steps: &[(f32, f32)], phases: bool) {
        let (x, y) = self.rt.find(key).unwrap();
        self.rt.pointer_move(x, y);
        let send = |w: &mut Self, dx, dy, phase, momentum| {
            let mut ev = WheelEvent::new(dx, dy);
            ev = ev.phase(phase).momentum(momentum).precise(true);
            (ev.x, ev.y) = (x, y);
            w.rt.wheel_event(ev);
            w.frames(1);
        };
        if phases {
            send(self, 0.0, 0.0, GesturePhase::Began, false);
        }
        for (dx, dy) in steps {
            send(self, *dx, *dy, GesturePhase::Moved, false);
        }
        if phases {
            send(self, 0.0, 0.0, GesturePhase::Ended, false);
            let (dx, dy) = *steps.last().unwrap();
            send(self, 0.0, 0.0, GesturePhase::Began, true);
            send(self, dx, dy, GesturePhase::Moved, true);
            send(self, 0.0, 0.0, GesturePhase::Ended, true);
        }
        self.frames(40);
    }

    fn press(&mut self, key: Key, mods: Mods) {
        let mut event = KeyEvent::from(key);
        event.mods = mods;
        self.rt.key(event);
        self.frames(1);
    }

    fn cmd(&mut self, c: char) {
        self.press(Key::Command(c), Mods::CMD);
    }

    /// Types text a character at a time; `\n` is Return and `\t` is Tab.
    fn keys(&mut self, text: &str) {
        for c in text.chars() {
            match c {
                '\n' => self.press(Key::Enter, Mods::NONE),
                '\t' => self.press(Key::Tab, Mods::NONE),
                _ => self.press(Key::Text(c.to_string()), Mods::NONE),
            }
        }
    }

    /// A call from a local agent.
    #[cfg(unix)]
    fn agent(&mut self, tool: &str, args: serde_json::Value) -> Result<serde_json::Value, String> {
        let mut reply = Err("not run".into());
        self.rt
            .update(|app, tx| reply = crate::agent::call(app, tool, args, tx));
        self.frames(1);
        reply
    }

    fn input(&self, name: &str) -> &str {
        self.rt.state.sheet().input(pos(name))
    }

    fn shown(&self, name: &str) -> String {
        self.rt.state.calc.display(self.rt.state.sheet(), pos(name))
    }

    fn selected(&self) -> String {
        self.rt.state.sel().rect().to_string()
    }
}

#[test]
fn a_table_fills_in_from_the_keyboard_alone() {
    let mut w = Window::blank();
    w.keys("Item\tCost\nTea\t$4.50\nCake\t$6\nTotal\t=sum(b2:b3\n");
    assert_eq!(w.input("B4"), "=SUM(B2:B3)");
    assert_eq!(w.shown("B4"), "$10.50");
    // Return went back to the column the row began in.
    assert_eq!(w.selected(), "A5");
}

#[test]
fn return_completes_the_usual_function_first() {
    for (typed, name) in [("=su", "SUM"), ("=co", "COUNT"), ("=sub", "SUBSTITUTE")] {
        let mut w = Window::blank();
        w.keys(typed);
        w.keys("\n");
        assert_eq!(w.rt.state.input.text, format!("={name}("));
    }
}

#[test]
fn pressing_cells_while_writing_a_formula_names_them() {
    let mut w = Window::blank();
    w.keys("2\n3\n4\n=sum(");
    w.drag(w.at("A1"), w.at("A3"));
    w.keys(")*");
    w.click_cell("A2");
    // Another press replaces the reference just written.
    w.click_cell("A3");
    w.keys("\n");
    assert_eq!(
        (w.input("A4"), w.shown("A4").as_str()),
        ("=SUM(A1:A3)*A3", "36")
    );
    // With no formula waiting for a cell, a press finishes the entry and selects.
    w.keys("5");
    w.click_cell("C2");
    assert_eq!((w.input("A5"), w.selected().as_str()), ("5", "C2"));
}

#[test]
fn escape_and_undo_give_back_what_was_there() {
    let mut w = Window::blank();
    w.keys("one\n");
    w.click_cell("A1");
    w.keys("two");
    w.press(Key::Escape, Mods::NONE);
    assert!(w.rt.find("table-budget").is_some());
    assert_eq!(w.input("A1"), "one");
    w.keys("two\n");
    w.cmd('z');
    assert_eq!(w.input("A1"), "one");
    w.press(
        Key::Command('z'),
        Mods {
            shift: true,
            ..Mods::CMD
        },
    );
    assert_eq!(w.input("A1"), "two");
}

#[test]
fn a_copied_formula_follows_its_new_place_and_a_cut_one_does_not() {
    let mut w = Window::blank();
    w.keys("1\t10\t=A1+$B$1\n2\n");
    w.click_cell("C1");
    w.cmd('c');
    w.click_cell("C2");
    w.cmd('v');
    w.frames(2);
    assert_eq!((w.input("C2"), w.shown("C2").as_str()), ("=A2+$B$1", "12"));
    w.cmd('x');
    w.click_cell("E5");
    w.cmd('v');
    w.frames(2);
    assert_eq!((w.input("C2"), w.input("E5")), ("", "=A2+$B$1"));
}

#[test]
fn rows_from_another_app_paste_as_cells() {
    let mut w = Window::blank();
    w.click_cell("B2");
    w.rt.paste("Name\tPaid\r\nSam\t$12\r\n");
    w.frames(2);
    assert_eq!(
        (
            w.input("B2"),
            w.input("C2"),
            w.input("B3"),
            w.shown("C3").as_str()
        ),
        ("Name", "Paid", "Sam", "$12.00")
    );
    assert_eq!(w.selected(), "B2:C3");
}

#[test]
fn dragging_the_fill_handle_continues_a_series() {
    let mut w = Window::blank();
    w.keys("10\n20\n");
    w.drag(w.at("A1"), w.at("A2"));
    let handle = w.rt.find("fill-handle").unwrap();
    w.drag(handle, w.at("A5"));
    assert_eq!(
        (w.shown("A3"), w.shown("A5"), w.shown("A6")),
        ("30".into(), "50".into(), String::new())
    );
    assert_eq!(w.selected(), "A1:A5");
    w.cmd('z');
    assert_eq!((w.input("A2"), w.input("A3")), ("20", ""));
}

#[test]
fn the_fill_handle_on_a_kept_header_row_drags_from_below_the_header() {
    let mut w = Window::blank();
    w.keys("Monday\n");
    w.rt.update(|app, tx| {
        app.command("header", tx);
    });
    w.frames(2);
    w.click_cell("A1");
    // The lower part of the dot, which hangs below the header over row 2.
    let (x, y) = w.rt.find("fill-handle").unwrap();
    w.drag((x, y + 4.0), w.at("A3"));
    assert_eq!(
        (w.shown("A2"), w.shown("A3")),
        ("Tuesday".into(), "Wednesday".into())
    );
}

#[test]
fn a_column_drags_wider_and_undoes_in_one_step() {
    let mut w = Window::blank();
    let before = w.rt.state.sheet().width(0);
    let (x, y) = w.rt.find("resize-0").unwrap();
    w.drag((x, y), (x + 60.0, y));
    assert_eq!(w.rt.state.sheet().width(0), before + 60.0);
    w.cmd('z');
    assert_eq!(w.rt.state.sheet().width(0), before);
}

#[test]
fn a_menu_command_and_a_colour_apply_to_the_whole_selection() {
    let mut w = Window::blank();
    w.keys("0.5\n0.25\n");
    w.drag(w.at("A1"), w.at("A2"));
    w.click("format");
    if rune::popup_menu_supported() {
        w.rt.resolve_popup(Some("percent")).unwrap();
    } else {
        w.click("menu-item-percent");
    }
    w.frames(2);
    assert_eq!((w.shown("A1"), w.shown("A2")), ("50%".into(), "25%".into()));
    w.click("fill-color");
    w.click("tint-Green");
    let fill = |n| w.rt.state.sheet().style(pos(n)).fill;
    assert_eq!(
        (fill("A1"), fill("A2"), fill("A3")),
        (
            Some(crate::engine::Tint::Green),
            Some(crate::engine::Tint::Green),
            None
        )
    );
}

#[test]
fn fills_come_in_shades_and_older_tailwind_fills_still_draw() {
    let mut w = Window::blank();
    w.keys("Sky\nSea\n");
    w.click_cell("A1");
    w.click("fill-color");
    assert!(w.rt.find("tint-Sky 400").is_none());
    w.click("tint-Deep Blue");
    assert_eq!(w.rt.state.popover, None);
    // The Light shade keeps the name tables saved before shades.
    w.click_cell("A2");
    w.click("fill-color");
    // No fill heads the gray column, which gives up its deepest gray for it.
    assert!(w.rt.find("tint-Deep Gray").is_none());
    w.click("tint-Pale Gray");
    assert_eq!(
        w.rt.state.sheet().style(pos("A2")).fill.unwrap().name(),
        "Pale Gray"
    );
    w.click("fill-color");
    w.click("tint-No Fill");
    assert_eq!(w.rt.state.sheet().style(pos("A2")).fill, None);
    w.click("fill-color");
    w.click("tint-Blue");

    let saved = store::Saved::of(w.rt.state.doc()).json();
    assert!(saved.contains(r#""fill":"deep blue""#), "{saved}");
    assert!(saved.contains(r#""fill":"blue""#), "{saved}");
    let older = saved.replace(r#""fill":"deep blue""#, r#""fill":"Sky 400""#);
    let back = store::Saved::parse(&older).unwrap().sheet();
    let fill = back.style(pos("A1")).fill.unwrap();
    assert_eq!(fill.fixed(), Some(0x00BCFF));
    assert_eq!(String::from(fill), "sky 400");
}

#[test]
fn selected_columns_sort_by_any_one_of_them() {
    let mut w = Window::blank();
    let rows = "Item\tCost\tTwice\tNote\n\
                Tent\t45\t=B2*2\tn1\n\
                Stove\t300\t=B3*2\tn2\n\
                Lamp\t120\t=B4*2\tn3\n\
                Total\t=SUM(B2:B4)\t\t";
    w.rt.update(|app, tx| {
        app.paste(rows, tx);
        app.command("header", tx);
    });
    let column = |w: &Window, c: &str| {
        (1..=5)
            .map(|r| w.shown(&format!("{c}{r}")))
            .collect::<Vec<_>>()
    };
    let sort = |w: &mut Window, id: &str| {
        w.click("more");
        w.rt.resolve_popup(Some(id)).unwrap();
        w.frames(2);
    };
    // Whole columns, starting the drag in A.
    let (a, c) = (w.rt.find("col-0").unwrap(), w.rt.find("col-2").unwrap());
    w.drag(a, c);
    sort(&mut w, "sort-down:1");
    assert_eq!(column(&w, "A"), ["Item", "Stove", "Lamp", "Tent", "Total"]);
    assert_eq!(column(&w, "B"), ["Cost", "300", "120", "45", "465"]);
    assert_eq!(column(&w, "C")[1..4], ["600", "240", "90"]);
    // What isn't selected stays.
    assert_eq!(column(&w, "D")[1..4], ["n1", "n2", "n3"]);

    w.drag(w.at("A2"), w.at("C4"));
    sort(&mut w, "sort-up:1");
    assert_eq!(column(&w, "A")[1..4], ["Tent", "Lamp", "Stove"]);
    w.cmd('z');
    assert_eq!(column(&w, "A")[1..4], ["Stove", "Lamp", "Tent"]);
}

#[test]
fn a_far_cell_is_scrolled_to_and_drawn() {
    let mut w = Window::blank();
    for _ in 0..3 {
        w.press(Key::Down, Mods::CMD);
    }
    w.keys("end");
    w.press(Key::Tab, Mods::NONE);
    w.frames(3);
    let name = Pos::new(0, w.rt.state.sel().active.row).to_string();
    assert_eq!(w.input(&name), "end");
    let (_, y) = w.rt.find(&name).expect("the cell is on screen");
    assert!((100.0..760.0).contains(&y), "drawn at {y}");
    // The wheel brings the top back.
    let (x, y) = (700.0, 400.0);
    w.rt.pointer_move(x, y);
    for _ in 0..40 {
        w.rt.wheel(x, y, 2000.0);
        w.frames(1);
    }
    w.frames(60);
    w.click_cell("B2");
    assert_eq!(w.selected(), "B2");
}

#[test]
fn cells_are_pressed_where_they_are_drawn_under_a_title_and_large_text() {
    let mut w = Window::blank();
    w.keys("name\tprice\nAlpha\t12\nBeta\t30\nGamma\t-4\n");
    w.rt.update(|app, tx| {
        app.change(tx, |s| {
            let look = std::rc::Rc::make_mut(&mut s.look);
            look.title = "Prices".into();
            look.stripes = true;
            look.cards.push(Card {
                label: "Total".into(),
                value: "=SUM(B:B)".into(),
                ..Card::default()
            });
            look.charts.push(Chart {
                title: "All".into(),
                kind: ChartKind::Bars,
                labels: "=A2:A4".into(),
                values: vec!["=B2:B4".into()],
                names: Vec::new(),
                colors: Vec::new(),
            });
            look.column(1).show = Some(Show::Bars);
            s.restyle(Rect::cell(pos("A3")), |st| st.size = Some(30));
        });
    });
    w.frames(3);
    // The chart takes the room there is, also when that changes.
    let middle = |w: &Window| {
        let [vx, _, vw, _] = w.rt.state.viewport;
        let (x, _) = w.rt.find("chart-0").unwrap();
        assert!((x - (vx + vw / 2.0)).abs() < 2.0, "{x} in {vw} from {vx}");
        vw
    };
    let before = middle(&w);
    w.rt.update(|app, _| app.sidebar = !app.sidebar);
    w.frames(90);
    assert!(middle(&w) > before);
    w.rt.update(|app, _| app.sidebar = !app.sidebar);
    w.frames(90);
    assert_eq!(middle(&w), before);
    let card = w.rt.find("card-0").expect("the card is drawn");
    assert!(w.rt.find("chart-0").is_some());
    let press = |w: &mut Window, name: &str| {
        let row = pos(name).row;
        let x = w.at(name).0;
        let y = crate::grid::row_middle(&w.rt.state, row);
        assert!((150.0..760.0).contains(&y), "{name} is at {y}");
        w.drag((x, y), (x, y));
        w.selected()
    };
    for name in ["B1", "A2", "B3", "B4", "A6"] {
        assert_eq!(press(&mut w, name), name);
        let (_, drawn) = (w.rt.find(name)).unwrap_or_else(|| {
            w.rt.find("selection")
                .unwrap_or((0.0, crate::grid::row_middle(&w.rt.state, pos(name).row)))
        });
        let y = crate::grid::row_middle(&w.rt.state, pos(name).row);
        assert!(
            (drawn - y).abs() < 3.0,
            "{name} is drawn at {drawn}, not {y}"
        );
    }
    // A press on a card selects nothing else.
    w.drag(card, card);
    assert_eq!(w.selected(), "A6");
    // All of it scrolls away, and the headings of the columns stay.
    let (x, y) = (700.0, 600.0);
    w.rt.pointer_move(x, y);
    for _ in 0..12 {
        w.rt.wheel(x, y, -100.0);
        w.frames(1);
    }
    w.frames(60);
    assert!(w.rt.find("card-0").is_none_or(|(_, y)| y < card.1 - 300.0));
    let far = crate::grid::row_middle(&w.rt.state, 40);
    let x = w.at("B2").0;
    w.drag((x, far), (x, far));
    assert_eq!(w.selected(), "B41");
    // Going up with the keyboard brings the first rows back under the headings.
    for _ in 0..2 {
        w.press(Key::Up, Mods::CMD);
    }
    w.frames(5);
    let sel = w.rt.state.sel().active;
    let y = crate::grid::row_middle(&w.rt.state, sel.row);
    let [_, top, _, h] = w.rt.state.viewport;
    assert!((top..top + h).contains(&y), "row {} is at {y}", sel.row);
}

#[test]
fn switching_tables_keeps_an_unfinished_entry_and_its_undo() {
    let mut w = Window::blank();
    w.keys("draft");
    w.click("table-budget");
    assert_eq!(w.rt.state.doc().title, "Monthly Budget");
    let id = w.rt.state.docs[0].id.clone();
    w.click(&format!("table-{id}"));
    assert_eq!(w.input("A1"), "draft");
    w.cmd('z');
    assert_eq!(w.input("A1"), "");
}

#[test]
fn renaming_updates_the_list_and_search_finds_it_by_its_cells() {
    let mut w = Window::blank();
    w.keys("quokka\n");
    w.click("title");
    w.keys("Zoo\n");
    assert_eq!(w.rt.state.docs[0].title, "Zoo");
    w.click("search");
    w.keys("quok");
    let found: Vec<&str> = w.rt.state.listed().map(|d| d.title.as_str()).collect();
    assert_eq!(found, ["Zoo"]);
}

#[test]
fn clicking_the_name_selects_it_and_a_second_click_places_the_caret() {
    let mut w = Window::open();
    assert_eq!(w.rt.state.doc().title, "Monthly Budget");
    w.click("title");
    w.keys("Trip");
    assert_eq!(w.rt.state.title.text, "Trip");
    // Inside the name already being edited, a click puts the caret among its letters.
    w.click("title");
    w.keys("s\n");
    let title = &w.rt.state.doc().title;
    assert_eq!(
        (title.len(), title.replacen('s', "", 1).as_str()),
        (5, "Trip")
    );
}

#[test]
fn a_long_name_gives_way_to_the_tools_in_the_narrowest_window() {
    let mut w = Window::open();
    w.click("title");
    w.keys("Kryptea Program and the Twelve Week Strength Plan\n");
    w.rt.set_viewport((720.0, 760.0), 2.0);
    w.frames(3);
    let rect = |key: &str| {
        let els = w.rt.elements();
        els.into_iter()
            .find(|e| e.key.as_deref() == Some(key))
            .unwrap()
            .rect
    };
    let (name, format) = (rect("title"), rect("format"));
    assert!(
        name[0] + name[2] < format[0],
        "{name:?} runs under {format:?}"
    );
}

#[test]
fn the_list_previews_what_formulas_in_the_first_column_show() {
    let mut w = Window::blank();
    w.keys("=C1\t\tBench press\n");
    let id = w.rt.state.docs[0].id.clone();
    let label = |w: &Window| {
        w.rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(&format!("table-{id}")))
            .and_then(|e| e.label)
            .unwrap()
    };
    assert_eq!(label(&w), "Untitled, Bench press");
    // Off screen, the table has no results of its own until it's opened.
    w.click("table-budget");
    assert_eq!(label(&w), "Untitled, Bench press");
}

#[test]
fn a_saved_table_opens_as_it_was() {
    let mut prefs = Prefs::memory();
    let mut w = Window::open();
    w.click_cell("C3");
    w.keys("$500\n");
    w.rt.update(|app, tx| {
        app.change(tx, |s| {
            let look = std::rc::Rc::make_mut(&mut s.look);
            (look.title, look.accent) = ("My month".into(), Some(Tint::Teal));
            look.column(0).title = Some("What".into());
        });
    });
    let doc = w.rt.state.doc();
    store::save(&mut prefs, doc);
    store::save_ids(&mut prefs, std::slice::from_ref(doc));
    let back: Vec<Doc> = store::load(&prefs).unwrap();
    assert_eq!((back.len(), back[0].title.as_str()), (1, "Monthly Budget"));
    assert!(back[0].sheet == doc.sheet);
}

#[test]
fn a_long_swipe_deletes_and_undo_puts_the_table_back() {
    for phases in [true, false] {
        let mut w = Window::open();
        let ids =
            |w: &Window| -> Vec<String> { w.rt.state.docs.iter().map(|d| d.id.clone()).collect() };
        let before = ids(&w);
        // Past the buttons, but not far enough to delete, which Notes takes about 3/4 of the row.
        w.trackpad("row-of-trip", &[(-40.0, 2.0); 4], phases);
        assert!(w.rt.state.swipe.is_open("trip") && ids(&w) == before);
        assert!(w.rt.take_haptics().is_empty());
        // Further, and the open table goes, with the next one opening in its place. A trackpad
        // taps once as the swipe gets far enough.
        w.trackpad("row-of-budget", &[(-60.0, 0.0); 4], phases);
        assert_eq!(w.rt.take_haptics().len(), 1);
        assert_eq!(ids(&w), ["trip", "mortgage", "books"]);
        assert_eq!(w.rt.state.doc().id, "trip");
        assert!(!w.rt.state.swipe.is_open("trip"));
        w.cmd('z');
        assert_eq!(ids(&w), before);
        assert_eq!(w.rt.state.doc().title, "Monthly Budget");
        // A press on an uncovered Delete still deletes too.
        w.trackpad("row-of-books", &[(-30.0, 0.0); 4], phases);
        w.click("Delete-books");
        assert_eq!(ids(&w), ["budget", "trip", "mortgage"]);
    }
}

#[test]
fn recently_deleted_keeps_tables_to_recover_or_delete_for_good() {
    let mut w = Window::open();
    for id in ["trip", "books"] {
        w.trackpad(&format!("row-of-{id}"), &[(-30.0, 0.0); 4], true);
        w.click(&format!("Delete-{id}"));
    }
    // An edit after deleting is what Undo takes back first.
    w.click_cell("A1");
    w.keys("x\n");
    w.cmd('z');
    assert!(w.rt.state.docs.iter().all(|d| d.id != "trip"));

    w.click("recently-deleted");
    let listed =
        |w: &Window| -> Vec<String> { w.rt.state.listed().map(|d| d.id.clone()).collect() };
    assert_eq!(listed(&w), ["books", "trip"]);
    assert!(w.rt.find("table-budget").is_none());
    // Here a long swipe only uncovers, since deleting is for good.
    w.trackpad("row-of-trip", &[(-60.0, 0.0); 4], true);
    assert!(w.rt.state.swipe.is_open("trip") && listed(&w).len() == 2);
    w.click("Recover-trip");
    assert_eq!(listed(&w), ["books"]);
    w.press(Key::Escape, Mods::NONE);
    assert!(w.rt.find("table-budget").is_some());
    let ids: Vec<&str> = w.rt.state.docs.iter().map(|d| d.id.as_str()).collect();
    assert_eq!(ids, ["budget", "trip", "mortgage"]);

    w.click("recently-deleted");
    w.trackpad("row-of-books", &[(-30.0, 0.0); 4], true);
    w.click("Delete-books");
    if cfg!(target_os = "linux") {
        w.click("menu-item-cancel");
        assert_eq!(listed(&w), ["books"]);
        // Asked from the row's own menu as well.
        w.rt.update(|app, _| app.swipe.close());
        w.frames(3);
        w.click("table-books");
        w.click("menu-item-purge");
        assert_eq!(listed(&w), ["books"]);
        w.click("menu-item-purge-now");
    }
    assert!(w.rt.state.deleted.is_empty() && !w.rt.state.showing_deleted);
    assert!(w.rt.find("recently-deleted").is_none());
    assert!(w.rt.state.prefs.get::<String>("table.books").is_none());
}

#[test]
fn a_deleted_table_is_kept_for_thirty_days() {
    let mut prefs = Prefs::memory();
    let now = 100 * store::KEEP_MS;
    let day = 86_400_000;
    let mut deleted = Vec::new();
    for (id, days) in [("old", 30), ("recent", 29)] {
        let doc = Doc::new(id.into(), id.into(), 0, Default::default());
        store::save(&mut prefs, &doc);
        deleted.push(store::Deleted {
            doc,
            at: now - days * day,
        });
    }
    store::save_deleted(&mut prefs, &deleted);
    let kept = store::load_deleted(&mut prefs, now);
    let kept: Vec<&str> = kept.iter().map(|d| d.doc.id.as_str()).collect();
    assert_eq!(kept, ["recent"]);
    assert!(prefs.get::<String>("table.old").is_none());
    assert_eq!(store::load_deleted(&mut prefs, now).len(), 1);
}

#[test]
fn a_small_swipe_a_scroll_or_a_press_leaves_the_list_closed() {
    let mut w = Window::open();
    w.trackpad("row-of-trip", &[(-3.0, 0.0); 5], true);
    assert!(!w.rt.state.swipe.is_open("trip"));
    w.trackpad("row-of-trip", &[(-20.0, -40.0); 5], true);
    assert!(!w.rt.state.swipe.is_open("trip"));
    w.trackpad("row-of-trip", &[(-30.0, 0.0); 4], true);
    // Pressing the uncovered row covers it again without opening the table.
    w.click("table-trip");
    assert!(!w.rt.state.swipe.is_open("trip"));
    assert_eq!(w.rt.state.doc().title, "Monthly Budget");
    // Swiping back closes it too.
    w.trackpad("row-of-trip", &[(-30.0, 0.0); 4], true);
    w.trackpad("row-of-trip", &[(30.0, 0.0); 4], true);
    assert!(!w.rt.state.swipe.is_open("trip"));
}

#[cfg(unix)]
mod agent {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_table_it_makes_waits_in_the_list_until_opened() {
        let mut w = Window::blank();
        w.keys("mine");
        let made = w
            .agent(
                "create_table",
                json!({"title": "Trip", "header": true, "rows": [
                    ["Item", "Each", "Count", "Total"],
                    ["Hotel", "$120", 3, "=b2*c2"],
                    ["Food", "$45.50", 4, "=b3*c3"],
                    ["Sum", null, null, "=sum(d2:d3"],
                ]}),
            )
            .unwrap();
        assert_eq!(made["results"]["D4"], "$542.00");
        // The person's half-typed cell is as they left it.
        assert_eq!(w.rt.state.input.text, "mine");
        assert_eq!(w.rt.state.docs[0].title, "Trip");
        assert_eq!(w.input("D4"), "");
        let id = &made["id"];
        assert!(w.agent("open_table", json!({"table": id})).is_err());

        w.press(Key::Enter, Mods::default());
        w.agent("open_table", json!({"table": id})).unwrap();
        assert_eq!(w.input("D4"), "=SUM(D2:D3)");
        let read = w
            .agent("read_table", json!({"table": id, "range": "B2:D2"}))
            .unwrap();
        assert_eq!(read["rows"], json!([["$120.00", "3", "$360.00"]]));
        assert_eq!(read["inputs"], json!({"B2": "$120", "D2": "=B2*C2"}));
    }

    #[test]
    fn its_edits_show_at_once_and_undo_one_call_at_a_time() {
        let mut w = Window::blank();
        let id = w.rt.state.doc().id.clone();
        w.agent("update_table", json!({"table": id, "title": "Live"}))
            .unwrap();
        w.agent(
            "write_cells",
            json!({"table": id, "start": "B2", "rows": [[1, true], [null, "=B2/0"]]}),
        )
        .unwrap();
        assert_eq!((w.shown("B2"), w.shown("C2")), ("1".into(), "TRUE".into()));
        assert_eq!(w.shown("C3"), "#DIV/0!");
        w.agent(
            "format_cells",
            json!({"table": id, "range": "B2:C2, D4", "fill": "Green", "bold": true}),
        )
        .unwrap();
        w.agent(
            "format_cells",
            json!({"table": id, "range": "B2", "fill": null}),
        )
        .unwrap();
        let style = |w: &Window, name| w.rt.state.sheet().style(pos(name));
        assert_eq!((style(&w, "B2").fill, style(&w, "B2").bold), (None, true));
        assert!(style(&w, "C2").fill.is_some());
        assert!(style(&w, "D4").bold && !style(&w, "C3").bold);

        w.cmd('z');
        w.cmd('z');
        assert!(!style(&w, "B2").bold && !style(&w, "D4").bold);
        w.cmd('z');
        assert_eq!(w.input("B2"), "");
        // A later save keeps the new name, which the title field must not put back.
        w.click("new");
        assert_eq!(w.rt.state.docs[1].title, "Live");
    }

    #[test]
    fn it_cannot_move_rows_under_a_cell_being_typed() {
        let mut w = Window::blank();
        let id = w.rt.state.doc().id.clone();
        w.agent(
            "update_table",
            json!({"table": id, "title": "Busy", "widths": {"B": 200}}),
        )
        .unwrap();
        assert_eq!(w.rt.state.sheet().width(1), 200.0);
        w.agent(
            "write_cells",
            json!({"table": id, "start": "A1", "rows": [[3], [1], [2], ["=SUM(A1:A3)"]]}),
        )
        .unwrap();
        w.click_cell("C1");
        w.keys("x");
        let insert = json!({"table": id, "at": "1", "count": 2});
        assert!(
            w.agent("insert_rows_or_columns", insert.clone())
                .unwrap_err()
                .contains("typing")
        );
        w.press(Key::Enter, Mods::default());
        assert_eq!(w.input("C1"), "x");

        w.agent("sort_rows", json!({"table": id, "column": "A"}))
            .unwrap();
        assert_eq!((w.input("A1"), w.input("A3")), ("1", "3"));
        assert_eq!(w.input("C3"), "x");
        w.agent("insert_rows_or_columns", insert).unwrap();
        assert_eq!(w.input("A6"), "=SUM(A3:A5)");
        w.agent("delete_rows_or_columns", json!({"table": id, "at": "B"}))
            .unwrap();
        assert_eq!(w.input("B5"), "x");
    }

    #[test]
    fn a_bad_call_says_what_is_wrong_and_changes_nothing() {
        let mut w = Window::blank();
        let id = w.rt.state.doc().id.clone();
        let before = w.rt.state.docs.len();
        for (tool, args, says) in [
            ("read_table", json!({"table": "Nope"}), "list_tables"),
            ("read_table", json!({"table": id, "range": "A1:"}), "range"),
            (
                "write_cells",
                json!({"table": id, "start": "ZZ499999", "rows": [["a"], ["b"], ["c"]]}),
                "past the last cell",
            ),
            (
                "format_cells",
                json!({"table": id, "range": "A2:ZZ500000", "bold": true}),
                "too many",
            ),
            (
                "format_cells",
                json!({"table": id, "range": "A1:J1000, A2001:J3000, A4001:J5000", "bold": true}),
                "too many",
            ),
            (
                "format_cells",
                json!({"table": id, "range": "A1, A3:", "bold": true}),
                "\"A3:\" isn’t a range",
            ),
            (
                "format_cells",
                json!({"table": id, "range": "A1", "colour": "Red"}),
                "colour",
            ),
            (
                "delete_rows_or_columns",
                json!({"table": id, "at": "0"}),
                "no row 0",
            ),
        ] {
            let error = w.agent(tool, args).unwrap_err();
            assert!(error.contains(says), "{tool}: {error}");
        }
        assert_eq!(w.rt.state.docs.len(), before);
        assert!(w.rt.state.sheet().cells().is_empty());
        assert!(w.rt.state.doc().undo.is_empty());
    }

    #[test]
    fn edits_to_a_table_off_screen_are_saved() {
        let dir = std::env::temp_dir().join(format!("tables-agent-{}", std::process::id()));
        let path = dir.join("prefs.json");
        let mut app = App::with(Prefs::at(&path));
        let (open, other) = (app.docs[0].id.clone(), app.docs[2].id.clone());
        let mut tx = rune::Tx::default();
        for (table, text) in [(&other, "theirs"), (&open, "ours")] {
            let args = json!({"table": table, "start": "H90", "rows": [[text]]});
            crate::agent::call(&mut app, "write_cells", args, &mut tx).unwrap();
        }
        assert_eq!(app.doc().id, open);
        app.save();
        let docs = store::load(&Prefs::at(&path)).unwrap();
        let input = |id: &str| {
            let doc = docs.iter().find(|d| d.id == id).unwrap();
            doc.sheet.input(pos("H90")).to_string()
        };
        assert_eq!(
            (input(&other), input(&open)),
            ("theirs".into(), "ours".into())
        );
        std::fs::remove_dir_all(&dir).ok();
    }
}

#[cfg(unix)]
#[test]
fn a_press_connects_an_installed_app_and_another_disconnects_it() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let home = std::env::temp_dir().join(format!("tables-connect-{}", std::process::id()));
    std::fs::remove_dir_all(&home).ok();
    let plist = |app: &str, id: &str| {
        let dir = home.join("Applications").join(app).join("Contents");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Info.plist"), format!("<string>{id}</string>")).unwrap();
    };
    plist("Claude.app", "com.anthropic.claudefordesktop");
    plist("ChatGPT.app", "com.openai.chat");

    // A linked settings file that only its owner can read.
    let (settings, kept) = (
        home.join("Library/Application Support/Claude/claude_desktop_config.json"),
        home.join("dotfiles.json"),
    );
    std::fs::create_dir_all(settings.parent().unwrap()).unwrap();
    std::fs::write(&kept, "{}").unwrap();
    std::fs::set_permissions(&kept, PermissionsExt::from_mode(0o600)).unwrap();
    symlink(&kept, &settings).unwrap();

    let mut w = Window::open();
    let apps = vec![home.join("Applications")];
    let connect = crate::connect::Connect::new(home.clone(), apps, "/Apps/Tables".into());
    w.rt.update(|app, _| app.connect = connect);
    w.rt.update(|app, tx| {
        app.command("agents", tx);
    });
    w.frames(3);
    assert!(
        w.rt.find("connect-ChatGPT").is_none(),
        "the older app has no servers"
    );

    w.click("connect-Claude");
    let saved: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&kept).unwrap()).unwrap();
    assert_eq!(
        saved["mcpServers"]["tables"],
        serde_json::json!({"command": "/Apps/Tables", "args": ["mcp"]})
    );
    assert!(settings.is_symlink());
    let mode = std::fs::metadata(&kept).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);

    w.frames(40);
    w.click("connect-Claude");
    assert!(!std::fs::read_to_string(&kept).unwrap().contains("Tables"));
    std::fs::remove_dir_all(&home).ok();
}

/// CSV files in the window.
mod files {
    use super::*;
    use crate::engine::locale::{self, Dates, Locale};
    use crate::engine::refs::MAX_ROWS;
    use std::path::PathBuf;

    const BOOKS: &str = "\
date,client,currency,amount,paid
2026-10-02,Nordlys,EUR,4200.00,yes
2026-10-09,Harbour,GBP,3150.50,yes
2026-10-21,Kestrel,USD,8800.00,no
2026-11-14,Nordlys,EUR,1250.00,no
";

    /// A window on a file in a folder of its own.
    struct Desk {
        w: Window,
        file: PathBuf,
    }

    impl Drop for Desk {
        fn drop(&mut self) {
            std::fs::remove_dir_all(self.file.parent().unwrap()).ok();
        }
    }

    impl Desk {
        fn on(name: &str, text: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("tables-{name}-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let rates = "date,currency,per_eur\n2026-10-01,USD,1.10\n2026-10-01,GBP,0.80\n";
            std::fs::write(dir.join("rates.csv"), rates).unwrap();
            let settings = "currency = \"EUR\"\nrates = \"rates.csv\"\n";
            std::fs::write(dir.join(".tables.toml"), settings).unwrap();
            let file = dir.join("books.csv");
            std::fs::write(&file, text).unwrap();
            let mut w = Window::open();
            let path = file.clone();
            w.rt.update(move |app, tx| app.open_file(&path, tx).unwrap());
            w.frames(3);
            Self { w, file }
        }

        fn text(&self) -> String {
            std::fs::read_to_string(&self.file).unwrap()
        }

        fn view(&self) -> String {
            std::fs::read_to_string(self.file.with_file_name("books.view.toml")).unwrap_or_default()
        }

        /// Has the window look at the disk, as it does by itself every so often.
        fn look(&mut self) {
            self.w.rt.update(|app, tx| app.files_changed(tx));
            self.w.frames(2);
        }

        fn says(&self, text: &str) -> bool {
            self.w
                .rt
                .elements()
                .iter()
                .any(|e| e.text.as_deref() == Some(text))
        }
    }

    #[test]
    fn an_edit_changes_one_cell_of_the_file_and_nothing_else() {
        let mut d = Desk::on("edit", BOOKS);
        assert_eq!(d.w.shown("D3"), "£3,150.50");
        d.w.click_cell("D3");
        d.w.keys("3200\n");
        d.w.frames(60);
        assert_eq!(d.text(), BOOKS.replace("3150.50", "3200.00"));
        assert_eq!(d.view(), "", "nothing about its looks changed");
        d.w.cmd('z');
        d.w.frames(60);
        assert_eq!(d.text(), BOOKS);
    }

    #[test]
    fn a_selected_column_totals_each_currency_and_all_of_them_together() {
        let mut d = Desk::on("totals", BOOKS);
        d.w.click("col-3");
        assert!(d.says("€5,450.00") && d.says("$8,800.00"));
        // 5450 + 3150.5 / 0.8 + 8800 / 1.1
        assert!(d.says("€17,388.13"), "at the rate on each row's date");
        assert!(d.says("at each row’s date"));
    }

    #[test]
    fn a_change_by_another_program_shows_and_can_be_undone() {
        let mut d = Desk::on("reload", BOOKS);
        std::fs::write(&d.file, BOOKS.replace("Harbour", "Harbour & Finch")).unwrap();
        d.look();
        assert_eq!(d.w.shown("B3"), "Harbour & Finch");
        d.w.cmd('z');
        d.w.frames(60);
        assert_eq!(d.text(), BOOKS);
    }

    #[test]
    fn an_edit_that_meets_another_programs_is_kept_beside_the_file() {
        let mut d = Desk::on("both", BOOKS);
        d.w.click_cell("B2");
        d.w.keys("Mine\n");
        let theirs = BOOKS.replace("Kestrel", "Theirs");
        std::fs::write(&d.file, &theirs).unwrap();
        d.w.frames(60);
        d.look();
        assert_eq!(d.text(), theirs);
        assert_eq!(d.w.shown("B4"), "Theirs");
        let dir = std::fs::read_dir(d.file.parent().unwrap()).unwrap();
        let aside = dir
            .flatten()
            .find(|f| f.file_name().to_string_lossy().contains("yours"))
            .expect("the losing version is kept");
        assert!(
            std::fs::read_to_string(aside.path())
                .unwrap()
                .contains("Mine")
        );
        assert!(d.w.rt.state.trouble.is_some());
    }

    #[test]
    fn a_filter_hides_rows_here_and_not_in_the_file() {
        let mut d = Desk::on("filter", BOOKS);
        d.w.click_cell("C3");
        d.w.rt.update(|app, tx| {
            app.command("filter:2:EUR", tx);
        });
        d.w.frames(2);
        let hidden = d.w.rt.state.calc.hidden().clone();
        assert!(hidden.contains(2) && hidden.contains(3) && !hidden.contains(4));
        d.w.click_cell("D2");
        d.w.press(Key::Down, Mods::NONE);
        assert_eq!(d.w.selected(), "D5", "arrows pass over hidden rows");
        d.w.frames(60);
        assert_eq!(d.text(), BOOKS);
        assert!(d.view().contains("filter"), "{}", d.view());
        d.w.rt.update(|app, tx| {
            app.command("unfilter:2", tx);
        });
        d.w.frames(60);
        assert_eq!(d.view(), "");
    }

    #[test]
    fn frozen_columns_stay_while_the_rest_scrolls() {
        let mut wide = String::from("name");
        for c in 1..40 {
            wide += &format!(",column {c}");
        }
        wide += "\nfirst";
        for c in 1..40 {
            wide += &format!(",value {c}");
        }
        let mut d = Desk::on("freeze", &(wide + "\n"));
        d.w.click_cell("A2");
        d.w.rt.update(|app, tx| {
            app.command("freeze", tx);
        });
        for _ in 0..38 {
            d.w.press(Key::Right, Mods::NONE);
        }
        d.w.frames(60);
        assert!(d.says("first") && d.says("value 38") && !d.says("value 2"));
        // Pressing the frozen column finds it, not what scrolled under it.
        let (x, y) = d.w.rt.find("A2").unwrap();
        d.w.drag((x, y), (x, y));
        assert_eq!(d.w.selected(), "A2");
    }

    /// A look at the app's own state, once it has been drawn again.
    fn folder_names(d: &Desk) -> Vec<(String, usize)> {
        let all = &d.w.rt.state.folders.all;
        all.iter().map(|g| (g.name.clone(), g.docs.len())).collect()
    }

    #[test]
    fn folders_list_their_files_by_title_and_fold() {
        let mut d = Desk::on("folders", BOOKS);
        let dir = d.file.parent().unwrap().to_path_buf();
        std::fs::write(dir.join("more.csv"), "a,b\n1,2\n").unwrap();
        std::fs::write(dir.join("more.view.toml"), "title = \"Other things\"\n").unwrap();
        let settings = std::fs::read_to_string(dir.join(".tables.toml")).unwrap();
        let folders =
            "[[folder]]\nname = \"Work\"\nsheets = [\"books.csv\", \"more.csv\", \"gone.csv\"]\n";
        std::fs::write(dir.join(".tables.toml"), settings + folders).unwrap();
        d.look();
        assert_eq!(folder_names(&d), [("Work".into(), 2)]);
        assert!(
            d.says("Other things"),
            "by its title, before it was ever opened"
        );
        // The next one in the folder, and round to the first.
        d.w.press(Key::PageDown, Mods::CTRL);
        d.w.frames(3);
        assert_eq!(d.w.rt.state.doc().title, "more.csv");
        d.w.press(Key::PageDown, Mods::CTRL);
        d.w.frames(3);
        assert_eq!(d.w.rt.state.doc().title, "books.csv");
        let (x, y) = d.w.rt.find("folder-Work/head").unwrap();
        d.w.drag((x, y), (x, y));
        assert!(!d.says("Other things"));
        // Searching looks in closed folders too.
        d.w.rt
            .update(|app, _| app.search = rune::TextEdit::new("other"));
        d.w.frames(3);
        assert!(d.says("Other things"));
        d.w.rt.update(|app, _| app.search.clear());
        // Showing one of its tables opens it again.
        let id = format!(
            "file:{}",
            dir.canonicalize().unwrap().join("more.csv").display()
        );
        d.w.rt.update(move |app, tx| app.select_doc(&id, tx));
        d.w.frames(3);
        assert!(!d.w.rt.state.folders.is_closed("Work"));
    }

    #[test]
    fn a_table_is_dragged_into_a_folder_and_taken_out() {
        let mut d = Desk::on("drag", BOOKS);
        let dir = d.file.parent().unwrap().to_path_buf();
        std::fs::write(dir.join("more.csv"), "a,b\n1,2\n").unwrap();
        crate::files::folders::put("Work", &[dir.canonicalize().unwrap().join("more.csv")])
            .unwrap();
        d.look();
        let id = d.w.rt.state.doc().id.clone();
        let from = d.w.rt.find(&format!("table-{id}")).unwrap();
        let to = d.w.rt.find("folder-Work").unwrap();
        d.w.drag(from, to);
        assert_eq!(folder_names(&d), [("Work".into(), 2)]);
        let kept = std::fs::read_to_string(dir.join(".tables.toml")).unwrap();
        assert!(kept.contains("\"books.csv\""), "{kept}");
        assert_eq!(d.w.rt.state.folders.over, None);
        // One of the app's own tables goes in the same folder.
        let own = (d.w.rt.state.docs.iter().find(|d| !d.is_file())).map(|d| d.id.clone());
        let own = own.unwrap();
        d.w.rt.update(move |app, _| app.move_to(&own, Some("work")));
        assert_eq!(folder_names(&d), [("Work".into(), 3)]);
        d.w.rt.update(|app, _| app.remove_folder("Work"));
        d.w.frames(2);
        assert_eq!(folder_names(&d), []);
        assert!(
            !std::fs::read_to_string(dir.join(".tables.toml"))
                .unwrap()
                .contains("folder")
        );
        assert!(d.w.rt.state.docs.iter().any(|d| d.title == "more.csv"));
    }

    #[test]
    fn a_closed_file_is_not_a_deleted_table_and_a_deleted_one_keeps_its_folder() {
        let mut d = Desk::on("closing", BOOKS);
        let file = d.w.rt.state.doc().id.clone();
        let own = (d.w.rt.state.docs.iter().find(|d| !d.is_file())).map(|d| d.id.clone());
        let own = own.unwrap();
        let (a, b, c) = (own.clone(), own.clone(), own.clone());
        d.w.rt.update(move |app, tx| {
            app.delete_doc(&file, tx);
            app.new_folder(&a, tx);
            app.named_folder(true);
        });
        assert!(d.w.rt.state.deleted.is_empty());
        assert!(d.file.exists());
        let name = d.w.rt.state.folders.of(&own).unwrap().name.clone();
        d.w.rt.update(move |app, tx| app.delete_doc(&b, tx));
        assert_eq!(d.w.rt.state.deleted.len(), 1);
        assert!(d.w.rt.state.folders.of(&own).is_none());
        d.w.rt.update(move |app, tx| app.restore(&c, tx));
        assert_eq!(d.w.rt.state.folders.of(&own).unwrap().name, name);
    }

    #[test]
    fn a_new_folder_is_named_where_it_stands() {
        let mut d = Desk::on("naming", BOOKS);
        let id = d.w.rt.state.doc().id.clone();
        d.w.rt.update(move |app, tx| app.new_folder(&id, tx));
        d.w.frames(3);
        d.w.keys("Books\n");
        d.w.frames(3);
        assert_eq!(folder_names(&d), [("Books".into(), 1)]);
        let dir = d.file.parent().unwrap();
        let kept = std::fs::read_to_string(dir.join(".tables.toml")).unwrap();
        assert!(kept.contains("name = \"Books\""), "{kept}");
    }

    #[test]
    fn a_cell_with_choices_is_picked_from_its_list() {
        let mut d = Desk::on("choices", BOOKS);
        let choices = "[[column]]\nname = \"paid\"\nchoices = [\"yes\", \"no\", \"never\"]\n";
        std::fs::write(d.file.with_file_name("books.view.toml"), choices).unwrap();
        d.look();
        d.w.click_cell("E2");
        d.w.press(Key::Enter, Mods::NONE);
        d.w.frames(2);
        assert_eq!(d.w.rt.state.picks(), ["yes", "no", "never"]);
        // Return alone leaves it as it is.
        d.w.press(Key::Enter, Mods::NONE);
        assert_eq!(d.w.input("E2"), "yes");
        d.w.click_cell("E2");
        d.w.press(Key::Enter, Mods::NONE);
        d.w.press(Key::Down, Mods::NONE);
        d.w.press(Key::Enter, Mods::NONE);
        assert_eq!(d.w.input("E2"), "no");
        assert_eq!(d.w.selected(), "E3");
        // Part of a word is enough.
        d.w.keys("nev\t");
        assert_eq!(d.w.input("E3"), "never");
        // And a press.
        d.w.click_cell("E4");
        d.w.press(Key::Enter, Mods::NONE);
        d.w.frames(2);
        d.w.click("choice-yes");
        assert_eq!(d.w.input("E4"), "yes");
        // An empty cell stays empty when nothing is chosen.
        d.w.click_cell("E5");
        d.w.press(Key::Delete, Mods::NONE);
        d.w.press(Key::Enter, Mods::NONE);
        d.w.press(Key::Enter, Mods::NONE);
        assert_eq!(d.w.input("E5"), "");
    }

    #[test]
    fn cells_are_pressed_where_they_are_drawn_among_wrapped_ones() {
        let long = "word ".repeat(40);
        let mut d = Desk::on("wrap", &BOOKS.replace("Harbour", long.trim()));
        let view = "[[column]]\nname = \"client\"\nwidth = 150\nwrap = true\n";
        std::fs::write(d.file.with_file_name("books.view.toml"), view).unwrap();
        d.look();
        let y = |d: &Desk, row| crate::grid::row_middle(&d.w.rt.state, row);
        assert!(y(&d, 2) - y(&d, 1) > 60.0, "the row grew");
        for name in ["D2", "D3", "D4", "D5"] {
            let (x, _) = d.w.at(name);
            let at = (x, y(&d, pos(name).row));
            d.w.drag(at, at);
            assert_eq!(d.w.selected(), name);
        }
        let (_, drawn) = d.w.rt.find("D4").unwrap();
        assert!((drawn - y(&d, 3)).abs() < 3.0);
        // A wider column needs fewer lines.
        let before = y(&d, 3);
        d.w.rt
            .update(|app, tx| app.change(tx, |s| s.set_width(1, 600.0)));
        d.w.frames(2);
        assert!(y(&d, 3) < before);
        // Totals under the data have notes too.
        let high = |d: &Desk| y(d, 8) - y(d, 7);
        let one = high(&d);
        d.w.rt.update(|app, tx| {
            app.change(tx, |s| s.enter(pos("B8"), &"word ".repeat(60)));
        });
        d.w.frames(2);
        assert!(high(&d) > one);
    }

    #[test]
    fn a_formula_and_a_link_lead_to_the_other_file() {
        let mut d = Desk::on("links", &BOOKS.replace("Kestrel", "rates.csv"));
        let view = "[[card]]\nlabel = \"Rates\"\nvalue = \"=1\"\nlink = \"rates.csv\"\n\n[[column]]\nname = \"client\"\nshow = \"links\"\n";
        std::fs::write(d.file.with_file_name("books.view.toml"), view).unwrap();
        d.look();
        let back = d.w.rt.state.doc().id.clone();
        let leads = |d: &mut Desk, go: &mut dyn FnMut(&mut Desk)| {
            go(d);
            d.w.frames(3);
            assert_eq!(d.w.rt.state.doc().title, "rates.csv");
            let back = back.clone();
            d.w.rt.update(move |app, tx| app.select_doc(&back, tx));
            d.w.frames(3);
        };
        leads(&mut d, &mut |d| d.w.click("card-0"));
        leads(&mut d, &mut |d| d.w.click("B4"));
        d.w.rt.update(|app, tx| {
            app.select(pos("G2"), pos("G2"));
            app.change(tx, |s| s.enter(pos("G2"), "='rates.csv'!C2"));
        });
        d.w.frames(3);
        leads(&mut d, &mut |d| d.w.click("follow"));
        leads(&mut d, &mut |d| d.w.press(Key::Enter, Mods::CTRL));
        // What names nothing here is only text.
        d.w.rt
            .update(|app, _| assert_eq!(app.lead(pos("B2")), None));
    }

    #[test]
    fn a_chart_says_its_exact_numbers_under_the_pointer() {
        let books = BOOKS.replace("GBP", "EUR").replace("USD", "EUR");
        let mut d = Desk::on("hover", &books);
        let view = "[[chart]]\ntitle = \"All\"\nkind = \"columns\"\nlabels = \"client\"\nvalues = [\"=D2:D5\"]\n\n\
                    [[chart]]\ntitle = \"Dots\"\nkind = \"scatter\"\nlabels = \"client\"\nvalues = [\"=SEQUENCE(4)\", \"=D2:D5\"]\n";
        std::fs::write(d.file.with_file_name("books.view.toml"), view).unwrap();
        d.look();
        d.w.frames(3);
        let over = |d: &mut Desk, key: &str, says: &str| {
            let all = d.w.rt.elements();
            let e = all.iter().find(|e| e.key.as_deref() == Some(key));
            let [x, y, w, h] = e.unwrap_or_else(|| panic!("no {key}")).rect;
            d.w.rt.pointer_move(x + w / 2.0, y + h / 2.0);
            d.w.frames(20);
            let all = d.w.rt.elements();
            let said: Vec<_> = all.iter().filter_map(|e| e.text.as_deref()).collect();
            assert!(said.iter().any(|s| s.contains(says)), "{key}: {said:?}");
        };
        over(&mut d, "at-1", "€3,150.50");
        over(&mut d, "dot-2", "€8,800.00");
    }

    #[test]
    fn find_goes_from_one_cell_to_the_next() {
        let mut d = Desk::on("find", BOOKS);
        d.w.cmd('f');
        d.w.keys("nord");
        d.w.frames(2);
        assert_eq!(d.w.selected(), "B2");
        assert!(d.says("1 of 2"));
        d.w.press(Key::Enter, Mods::NONE);
        assert_eq!(d.w.selected(), "B5");
        d.w.press(Key::Escape, Mods::NONE);
        d.w.frames(2);
        assert!(d.w.rt.state.find.is_none());
    }

    #[test]
    fn what_is_typed_in_the_local_style_is_kept_in_the_files() {
        let belgian = Locale {
            decimal: ',',
            group: '.',
            dates: Dates::Slashes,
            month_first: false,
            ..Locale::US
        };
        let mut d = Desk::on("style", BOOKS);
        locale::with(belgian, || {
            d.w.click_cell("D2");
            d.w.keys("1.234,56\n");
            d.w.click_cell("A2");
            d.w.keys("3/12/2026\n");
            d.w.frames(60);
        });
        let line = "2026-12-03,Nordlys,EUR,1234.56,yes";
        assert_eq!(d.text().lines().nth(1), Some(line));
    }

    #[test]
    fn a_formula_beside_the_data_is_kept_with_its_result_in_the_file() {
        let mut d = Desk::on("formula", BOOKS);
        d.w.click_cell("F1");
        d.w.keys("in_eur\n=SUMIN(\"EUR\",[@amount],[@date])\n");
        d.w.frames(60);
        assert_eq!(
            d.text().lines().nth(1),
            Some("2026-10-02,Nordlys,EUR,4200.00,yes,4200")
        );
        assert!(d.view().contains("SUMIN"), "{}", d.view());
        d.look();
        assert_eq!(d.w.input("F2"), "=SUMIN(\"EUR\",[@amount],[@date])");
    }

    #[test]
    fn an_agent_edits_a_file_by_its_path() {
        let mut d = Desk::on("agent", BOOKS);
        d.w.click("new");
        let opened =
            d.w.agent("open_file", serde_json::json!({"path": d.file}))
                .unwrap();
        let id = opened["id"].as_str().unwrap().to_string();
        let wrote = d.w.agent(
            "write_cells",
            serde_json::json!({"table": id, "start": "E4", "rows": [["yes"]]}),
        );
        assert!(wrote.is_ok(), "{wrote:?}");
        d.w.frames(60);
        assert!(d.text().contains("8800.00,yes"));
        assert!(d.w.rt.state.sheet().rows() < MAX_ROWS);
    }
}

#[test]
fn a_window_with_only_files_opens_on_the_last_used() {
    let dir = std::env::temp_dir().join(format!("tables-files-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let paths = ["a.csv", "b.csv"].map(|n| dir.join(n));
    for p in &paths {
        std::fs::write(p, "name,price\nAlpha,12\n").unwrap();
    }
    let mut prefs = Prefs::memory();
    store::save_ids(&mut prefs, &[]);
    let files: Vec<(&std::path::PathBuf, i64)> = paths.iter().zip([5, 9]).collect();
    prefs
        .set("files", &serde_json::to_string(&files).unwrap())
        .unwrap();
    let mut app = App::with(prefs);
    assert_eq!((app.docs.len(), app.doc().title.as_str()), (1, ""));
    app.list_files();
    assert_eq!((app.docs.len(), app.open), (2, 0));
    assert!(app.doc().file.as_ref().unwrap().path.ends_with("b.csv"));
    assert_eq!(app.sheet().input(pos("A2")), "Alpha");
    std::fs::remove_dir_all(&dir).ok();
}
