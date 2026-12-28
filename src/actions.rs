//! Commands from keys, menus and the toolbar, and moving around the grid.

use rune::{Key, KeyEvent, PopupItem, PopupMenu, Tx};

use crate::app::{App, Clip, Popover};
use crate::edit::Place;
use crate::engine::filter::{Filter, Op};
use crate::engine::schema::{Column, Money};
use crate::engine::{
    Cell, Cur, Format, HAlign, Pos, Rect, Splice, Style, Tint, Value, col_name, delimited, locale,
    value,
};
use crate::grid;
use crate::store::Selection;

impl App {
    pub fn select(&mut self, active: Pos, far: Pos) {
        self.doc_mut().select(Selection { active, far });
        self.popover = None;
    }

    /// Moves the active cell, or the selection's far corner when extending.
    pub fn go(&mut self, step: (i32, i32), extend: bool, tx: &mut Tx) {
        let sel = self.sel();
        let to = grid::step(self, if extend { sel.far } else { sel.active }, step);
        self.select(if extend { sel.active } else { to }, to);
        self.tab_from = None;
        grid::reveal(self, to, tx);
    }

    /// Jumps to the end of the run of filled cells, as Command-arrow does.
    fn jump(&mut self, step: (i32, i32), extend: bool, tx: &mut Tx) {
        let sel = self.sel();
        let filled = |p: Pos| self.calc.values().contains_key(&p);
        let mut p = if extend { sel.far } else { sel.active };
        let first = grid::step(self, p, step);
        let within = filled(p) && filled(first);
        p = first;
        loop {
            let next = grid::step(self, p, step);
            if next == p || (within && !filled(next)) || (!within && filled(p)) {
                break;
            }
            p = next;
        }
        self.select(if extend { sel.active } else { p }, p);
        grid::reveal(self, p, tx);
    }

    /// After Return: down a row, back to where a run of Tabs began.
    pub fn next_row(&mut self, back: bool, tx: &mut Tx) {
        let from = self.tab_from.take();
        if let Some(col) = from.filter(|_| !back) {
            let row = self.sel().active.row;
            self.select(Pos::new(col, row), Pos::new(col, row));
        }
        self.go((0, if back { -1 } else { 1 }), false, tx);
    }

    pub fn next_col(&mut self, back: bool, tx: &mut Tx) {
        let from = self.tab_from.unwrap_or(self.sel().active.col);
        self.go((if back { -1 } else { 1 }, 0), false, tx);
        self.tab_from = Some(from);
    }

    /// Keys no text field took.
    pub fn key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        self.swipe.close();
        let (shift, cmd) = (ev.mods.shift, ev.mods.cmd);
        if let Key::Command(c) = &ev.key {
            let id = match (c, shift) {
                ('n', false) => "new",
                // A Mac's menu bar has these.
                #[cfg(not(any(target_os = "macos", target_arch = "wasm32")))]
                ('o', false) => "open",
                #[cfg(not(any(target_os = "macos", target_arch = "wasm32")))]
                ('e', true) => "export",
                ('\\', _) => "sidebar",
                ('f', _) => "find",
                ('g', false) => "find-next",
                ('g', true) => "find-back",
                _ if tx.text_focused() => return false,
                ('z', false) => "undo",
                ('z', true) | ('y', _) => "redo",
                ('c', _) => "copy",
                ('x', _) => "cut",
                ('b', _) => "bold",
                ('i', _) => "italic",
                ('d', _) => "fill-down",
                ('r', _) => "fill-right",
                ('a', _) => "select-all",
                _ => return false,
            };
            return self.command(id, tx);
        }
        if tx.text_focused() || self.editing.is_some() {
            return false;
        }
        if ev.key == Key::Down && ev.mods.alt && self.can_pick(self.sel().active) {
            self.begin_edit(Place::Cell, None, tx);
            return true;
        }
        if ev.key == Key::Enter
            && (cmd || ev.mods.ctrl)
            && let Some(lead) = self.lead(self.sel().active)
        {
            self.follow(&lead.to, tx);
            return true;
        }
        if let Some(step) = grid::arrow(&ev.key) {
            if cmd {
                self.jump(step, shift, tx);
            } else {
                self.go(step, shift, tx);
            }
            return true;
        }
        if let (Key::PageDown | Key::PageUp, true) = (&ev.key, cmd || ev.mods.ctrl) {
            self.go_beside(ev.key == Key::PageUp, tx);
            return true;
        }
        let page = ((self.viewport[3] - grid::HEAD_H) / grid::ROW_H).max(2.0) as i32 - 1;
        match &ev.key {
            Key::Text(t) if !cmd && !ev.mods.ctrl && !t.chars().any(char::is_control) => {
                self.begin_edit(Place::Cell, Some(t), tx);
            }
            Key::Enter | Key::Function(2) => self.begin_edit(Place::Cell, None, tx),
            Key::Tab => self.next_col(shift, tx),
            Key::Backspace | Key::Delete => return self.command("clear", tx),
            Key::PageDown => self.go((0, page), shift, tx),
            Key::PageUp => self.go((0, -page), shift, tx),
            Key::Home => self.go((-(crate::engine::refs::MAX_COLS as i32), 0), shift, tx),
            Key::Escape if self.popover.is_some() => self.popover = None,
            Key::Escape if self.find.is_some() => self.close_find(tx),
            Key::Escape if self.showing_deleted => self.showing_deleted = false,
            Key::Escape => self.clip = None,
            _ => return false,
        }
        true
    }

    /// Runs a named command. Menus, keys and the toolbar all come here.
    pub fn command(&mut self, id: &str, tx: &mut Tx) -> bool {
        self.popover = None;
        // These leave a cell being edited as it is.
        match id {
            "sidebar" => {
                self.sidebar = !self.sidebar;
                return true;
            }
            "find" => {
                self.commit(tx);
                self.open_find(tx);
                return true;
            }
            "find-next" | "find-back" if self.find.is_some() => {
                self.find_next(id == "find-back", tx);
                return true;
            }
            "deleted" => {
                self.swipe.close();
                self.sidebar = true;
                self.showing_deleted = !self.showing_deleted && !self.deleted.is_empty();
                return true;
            }
            #[cfg(unix)]
            "agents" => {
                // The panel opens from the sidebar.
                self.sidebar = true;
                self.connect.look();
                self.popover = Some(Popover::Agents);
                return true;
            }
            "sum" | "average" | "count" | "min" | "max" if self.editing.is_none() => {
                self.total(id, tx);
                return true;
            }
            _ => self.commit(tx),
        }
        let r = self.sel().rect();
        let rows = |at, count| Splice {
            cols: false,
            at,
            count,
        };
        let cols = |at, count| Splice {
            cols: true,
            at,
            count,
        };
        let (w, h) = (i64::from(r.cols()), i64::from(r.rows()));
        match id {
            "new" => self.new_doc("", Default::default(), tx),
            "undo" | "redo" => self.undo(tx, id == "redo"),
            "copy" | "cut" => self.copy(id == "cut", tx),
            "paste" => tx.request_paste(),
            "clear" => self.change(tx, |s| s.clear(r)),
            "clear-style" => self.change(tx, |s| s.restyle(r, |st| *st = Style::default())),
            "select-all" => {
                let last = Pos::new(self.sheet().cols() - 1, self.sheet().rows() - 1);
                self.select(Pos::new(0, 0), last);
            }
            "bold" => {
                let on = !self.style().bold;
                self.restyle(tx, move |st| st.bold = on);
            }
            "italic" => {
                let on = !self.style().italic;
                self.restyle(tx, move |st| st.italic = on);
            }
            "left" => self.align(HAlign::Left, tx),
            "center" => self.align(HAlign::Center, tx),
            "right" => self.align(HAlign::Right, tx),
            "auto" => self.format(Format::Auto, tx),
            "number" => self.format(Format::Number, tx),
            "currency" => self.money(self.currency(), tx),
            "percent" => self.format(Format::Percent, tx),
            "date" => self.format(Format::Date, tx),
            "date-time" => self.format(Format::DateTime, tx),
            "text" => self.format(Format::Text, tx),
            "more-decimals" => self.decimals(1, tx),
            "fewer-decimals" => self.decimals(-1, tx),
            "row-above" => self.change(tx, |s| s.splice(rows(r.min.row, h))),
            "row-below" => self.change(tx, |s| s.splice(rows(r.max.row + 1, h))),
            "col-left" => self.change(tx, |s| s.splice(cols(r.min.col, w))),
            "col-right" => self.change(tx, |s| s.splice(cols(r.max.col + 1, w))),
            "delete-rows" => {
                self.change(tx, |s| s.splice(rows(r.min.row, -h)));
                let active = self.sel().active;
                self.select(
                    Pos::new(active.col, r.min.row),
                    Pos::new(active.col, r.min.row),
                );
            }
            "delete-cols" => {
                self.change(tx, |s| s.splice(cols(r.min.col, -w)));
                let active = self.sel().active;
                self.select(
                    Pos::new(r.min.col, active.row),
                    Pos::new(r.min.col, active.row),
                );
            }
            "sort-up" | "sort-down" => self.sort(self.sel().active.col, id == "sort-down", tx),
            "header" => self.change(tx, |s| s.header = !s.header),
            "freeze" => {
                let n = if self.sheet().freeze > 0 {
                    0
                } else {
                    r.max.col + 1
                };
                self.change(tx, |s| s.freeze = n);
            }
            "hide-cols" => {
                self.change(tx, |s| {
                    (r.min.col..=r.max.col).for_each(|c| s.set_hidden(c, true));
                });
                let (row, cols) = (self.sel().active.row, self.sheet().cols());
                let near = (r.max.col + 1..cols).chain((0..r.min.col).rev());
                if let Some(c) = near.into_iter().find(|c| !self.sheet().is_hidden(*c)) {
                    self.select(Pos::new(c, row), Pos::new(c, row));
                }
            }
            "show-cols" => self.change(tx, |s| {
                (0..s.cols()).for_each(|c| s.set_hidden(c, false));
            }),
            "fit-cols" => self.change(tx, |s| {
                (r.min.col..=r.max.col).for_each(|c| s.reset_width(c));
            }),
            "filter-off" => self.change(tx, |s| s.filters = Default::default()),
            "fill-down" => self.fill_edge(true, tx),
            "fill-right" => self.fill_edge(false, tx),
            "copy-csv" => tx.copy(self.csv()),
            #[cfg(not(target_arch = "wasm32"))]
            "open" => self.open_dialog(tx),
            #[cfg(not(target_arch = "wasm32"))]
            "import" => self.import(tx),
            #[cfg(not(target_arch = "wasm32"))]
            "export" => self.export(tx),
            #[cfg(not(target_arch = "wasm32"))]
            "export-xlsx" => self.export_as("xlsx", tx),
            #[cfg(not(target_arch = "wasm32"))]
            "export-pdf" => self.export_as("pdf", tx),
            #[cfg(not(target_arch = "wasm32"))]
            "folder" => self.pick_place(id, tx),
            "follow" => {
                if let Some(lead) = self.lead(self.sel().active) {
                    self.follow(&lead.to, tx);
                }
            }
            "duplicate" => {
                let id = self.doc().id.clone();
                self.duplicate_doc(&id, tx);
            }
            "delete" => {
                let id = self.doc().id.clone();
                self.delete_doc(&id, tx);
            }
            _ => return self.command_on(id, tx),
        }
        true
    }

    /// Commands that carry what they apply to: `sort-up:2`, `currency:EUR`, `filter:3:paid`.
    fn command_on(&mut self, id: &str, tx: &mut Tx) -> bool {
        let Some((way, what)) = id.split_once(':') else {
            return false;
        };
        match (way, what.parse::<u32>()) {
            ("sort-up" | "sort-down", Ok(col)) => self.sort(col, way == "sort-down", tx),
            ("unfilter", Ok(col)) => self.change(tx, |s| s.set_filter(col, None)),
            ("currency", _) => match Cur::new(what) {
                Some(cur) => self.money(cur, tx),
                None => return false,
            },
            ("filter" | "filter-not", _) => {
                let Some((Ok(col), value)) = what.split_once(':').map(|(c, v)| (c.parse(), v))
                else {
                    return false;
                };
                self.filter(col, value, way == "filter-not", tx);
            }
            #[cfg(not(target_arch = "wasm32"))]
            ("set-numbers" | "set-dates" | "set-clock" | "set-currency", _) => {
                let key = &way["set-".len()..];
                let to = (what != "system").then_some(what);
                match crate::files::project::set_user(key, to) {
                    Ok(()) => self.files_changed(tx),
                    Err(e) => self.trouble = Some(e),
                }
            }
            _ => return false,
        }
        true
    }

    /// The currency totals are shown in.
    pub fn currency(&self) -> Cur {
        #[cfg(not(target_arch = "wasm32"))]
        return self.settings.currency;
        #[cfg(target_arch = "wasm32")]
        locale::current().currency
    }

    /// Adds a value to the ones a column shows, or takes it away again.
    fn filter(&mut self, col: u32, value: &str, not: bool, tx: &mut Tx) {
        let op = if not { Op::Not } else { Op::Is };
        let mut f = match self.sheet().filters.get(&col) {
            Some(f) if f.op == op => f.clone(),
            _ => Filter {
                op,
                values: Vec::new(),
            },
        };
        match f.values.iter().position(|v| v == value) {
            Some(i) => {
                f.values.remove(i);
            }
            None => f.values.push(value.into()),
        }
        let f = (!f.values.is_empty()).then_some(f);
        self.change(tx, |s| s.set_filter(col, f));
        // Rows have gone from under the pointer.
        let active = self.sel().active;
        if self.calc.hidden().contains(active.row) {
            let to = grid::step(self, active, (0, 1));
            self.select(to, to);
        }
    }

    /// Changes how the selection shows: whole columns of a file, or its cells.
    fn show_as(&mut self, tx: &mut Tx, columns: impl Fn(&mut Column), cells: impl Fn(&mut Style)) {
        let r = self.sel().rect();
        self.change(tx, |s| {
            if !s.set_columns(r, columns) {
                s.restyle(r, cells);
            }
        });
        if self.sheet().file.is_some() {
            self.refit = true;
            self.recalc();
        }
    }

    fn money(&mut self, cur: Cur, tx: &mut Tx) {
        let r = self.sel().rect();
        self.change(tx, |s| s.set_currency(r, cur));
        if self.sheet().file.is_some() {
            self.refit = true;
            self.recalc();
        }
    }

    /// The active cell's style, which the toolbar shows.
    pub fn style(&self) -> Style {
        self.sheet().style(self.sel().active)
    }

    /// The cell the toolbar speaks of: the active one, or under a heading when a column is selected.
    pub fn shown_cell(&self) -> Pos {
        let (p, r) = (self.sel().active, self.sel().rect());
        if p.row == 0 && self.sheet().header && r.rows() == self.sheet().rows() {
            return grid::step(self, p, (0, 1));
        }
        p
    }

    /// The active cell's format, including one a formula took from its inputs.
    pub fn shown_format(&self) -> Format {
        self.calc
            .values()
            .get(&self.shown_cell())
            .map_or(self.style().format, |c| c.format)
    }

    pub fn restyle(&mut self, tx: &mut Tx, f: impl Fn(&mut Style)) {
        let r = self.sel().rect();
        self.change(tx, |s| s.restyle(r, f));
    }

    fn align(&mut self, a: HAlign, tx: &mut Tx) {
        let next = (self.style().align != Some(a)).then_some(a);
        self.restyle(tx, move |st| st.align = next);
    }

    fn format(&mut self, format: Format, tx: &mut Tx) {
        self.show_as(
            tx,
            |c| {
                c.format = format;
                c.decimals = None;
                c.money = Money::None;
            },
            |st| {
                st.format = format;
                st.decimals = None;
                st.currency = None;
            },
        );
        #[cfg(not(target_arch = "wasm32"))]
        if format == Format::Auto && self.sheet().file.is_some() {
            // What the file itself suggests, as when it was opened.
            let r = self.sel().rect();
            let i = self.open;
            crate::files::automatic(&mut self.docs[i].sheet, r.min.col..=r.max.col);
            self.refit = true;
            self.recalc();
        }
    }

    pub fn tint(&mut self, fill: bool, tint: Option<Tint>, tx: &mut Tx) {
        self.commit(tx);
        self.restyle(tx, move |st| {
            if fill {
                st.fill = tint
            } else {
                st.color = tint
            }
        });
        self.popover = None;
    }

    fn decimals(&mut self, by: i8, tx: &mut Tx) {
        // Step from what the active cell shows now.
        let shown = self.calc.display(self.sheet(), self.sel().active);
        let places = shown
            .split_once(locale::current().decimal)
            .map_or(0, |(_, f)| f.bytes().take_while(u8::is_ascii_digit).count());
        let next = (places as i8 + by).clamp(0, 10) as u8;
        self.show_as(
            tx,
            |c| c.decimals = Some(next),
            |st| st.decimals = Some(next),
        );
    }

    /// Sorts the selected rows by one of their columns, or the rows around a single cell.
    fn sort(&mut self, col: u32, descending: bool, tx: &mut Tx) {
        let sel = self.sel();
        let r = self.sheet().trim(sel.rect());
        let region = if r.rows() > 1 && r.cols() > 1 {
            self.sheet().sort_within(r)
        } else {
            self.sheet().sort_region(Pos::new(col, sel.active.row))
        };
        if let Some(region) = region {
            let values = self.calc.values().clone();
            self.change(tx, |s| s.sort(region, col, descending, &values));
        }
    }

    /// Copies the selection's first row or column over the rest of it, or into a single cell from
    /// its neighbour.
    fn fill_edge(&mut self, down: bool, tx: &mut Tx) {
        let r = self.sel().rect();
        let (src, dst) = if down {
            let top = if r.rows() == 1 {
                r.min.row.saturating_sub(1)
            } else {
                r.min.row
            };
            let row = |a, b| Rect::new(Pos::new(r.min.col, a), Pos::new(r.max.col, b));
            (row(top, top), row(top, r.max.row))
        } else {
            let left = if r.cols() == 1 {
                r.min.col.saturating_sub(1)
            } else {
                r.min.col
            };
            let col = |a, b| Rect::new(Pos::new(a, r.min.row), Pos::new(b, r.max.row));
            (col(left, left), col(left, r.max.col))
        };
        self.change(tx, |s| s.fill(src, dst));
    }

    /// Totals the selection beneath it, or starts a total of the numbers above the active cell.
    fn total(&mut self, id: &str, tx: &mut Tx) {
        let name = id.to_uppercase();
        let r = self.sheet().trim(self.sel().rect());
        let numbers = self.calc.summary(r).numbers;
        if !r.is_single() && numbers > 0 {
            let row = r.max.row + 1;
            let cols: Vec<u32> = (r.min.col..=r.max.col)
                .filter(|c| {
                    self.calc
                        .summary(Rect::new(Pos::new(*c, r.min.row), Pos::new(*c, r.max.row)))
                        .numbers
                        > 0
                })
                .collect();
            self.change(tx, |s| {
                for col in &cols {
                    let above = Rect::new(Pos::new(*col, r.min.row), Pos::new(*col, r.max.row));
                    s.enter(Pos::new(*col, row), &format!("={name}({above})"));
                }
            });
            let to = Pos::new(cols[0], row);
            self.select(to, to);
            grid::reveal(self, to, tx);
            return;
        }
        let at = self.sel().active;
        let number = |row: u32| {
            matches!(
                self.calc.value(Pos::new(at.col, row)),
                Value::Num(_) | Value::Money(..)
            )
        };
        let mut top = at.row;
        while top > 0 && number(top - 1) {
            top -= 1;
        }
        if top < at.row {
            let above = Rect::new(Pos::new(at.col, top), Pos::new(at.col, at.row - 1));
            self.begin_edit(Place::Cell, Some(&format!("={name}({above})")), tx);
        } else {
            self.begin_edit(Place::Cell, Some(&format!("={name}(")), tx);
        }
    }

    fn copy(&mut self, cut: bool, tx: &mut Tx) {
        let rect = self.sheet().trim(self.sel().rect());
        let rows = (rect.min.row..=rect.max.row).map(|r| {
            (rect.min.col..=rect.max.col)
                .map(|c| self.calc.display(self.sheet(), Pos::new(c, r)))
                .collect()
        });
        let text = delimited::write(rows, '\t');
        let cells = rect
            .iter()
            .map(|p| self.sheet().cell(p).cloned().unwrap_or_default())
            .collect();
        tx.copy(text.clone());
        self.clip = Some(Clip {
            text,
            doc: self.doc().id.clone(),
            rect,
            cells,
            cut,
        });
    }

    pub fn paste(&mut self, text: &str, tx: &mut Tx) {
        self.commit(tx);
        let at = self.sel().rect();
        // Line endings may come back changed from the system clipboard.
        let same = |a: &str, b: &str| {
            a.replace("\r\n", "\n").trim_end_matches('\n') == b.trim_end_matches('\n')
        };
        let clip = self.clip.take().filter(|c| same(text, &c.text));
        // A copy pastes again and again; a cut moves its cells once.
        self.clip = clip.clone().filter(|c| !c.cut);
        let landed = if let Some(c) = clip {
            let (w, h) = (c.rect.cols(), c.rect.rows());
            // A copy repeats to fill a selection that is a multiple of its size.
            let dst = self.sheet().trim(at);
            let tiles = !c.cut && dst.cols().is_multiple_of(w) && dst.rows().is_multiple_of(h);
            let max = if tiles {
                dst.max
            } else {
                Pos::new(at.min.col + w - 1, at.min.row + h - 1)
            };
            let dst = Rect::new(at.min, max);
            let (cells, cut, src) = (c.cells, c.cut && c.doc == self.doc().id, c.rect);
            self.change(tx, |s| {
                if cut {
                    for p in src.iter() {
                        s.put(p, Cell::default());
                    }
                }
                for p in dst.iter() {
                    let (dc, dr) = ((p.col - dst.min.col) % w, (p.row - dst.min.row) % h);
                    let mut cell = cells[(dr * w + dc) as usize].clone();
                    if cell.is_formula() && !cut {
                        let (dcol, drow) = (
                            i64::from(p.col) - i64::from(src.min.col + dc),
                            i64::from(p.row) - i64::from(src.min.row + dr),
                        );
                        cell.input =
                            crate::engine::parse::shift_input(&cell.input, dcol, drow).into();
                    }
                    s.put(p, cell);
                }
            });
            dst
        } else {
            let style = locale::current();
            let rows: Vec<Vec<String>> = delimited::read(text, '\t')
                .into_iter()
                .map(|r| r.iter().map(|s| value::typed(s, &style)).collect())
                .collect();
            let w = rows.iter().map(Vec::len).max().unwrap_or(1) as u32;
            // One copied value fills the whole selection.
            let single = rows.len() == 1 && w == 1;
            let dst = if single {
                self.sheet().trim(at)
            } else {
                Rect::new(
                    at.min,
                    Pos::new(at.min.col + w - 1, at.min.row + rows.len() as u32 - 1),
                )
            };
            self.change(tx, |s| {
                if single {
                    dst.iter().for_each(|p| s.enter(p, &rows[0][0]));
                    return;
                }
                for (r, row) in rows.iter().enumerate() {
                    for (c, input) in row.iter().enumerate() {
                        s.enter(
                            Pos::new(dst.min.col + c as u32, dst.min.row + r as u32),
                            input,
                        );
                    }
                }
            });
            dst
        };
        self.select(landed.min, landed.max);
    }

    /// The table as shown, for other spreadsheets.
    fn csv(&self) -> String {
        let (cols, rows) = self.sheet().used();
        let row = |r| {
            (0..cols)
                .map(|c| self.calc.display(self.sheet(), Pos::new(c, r)))
                .collect()
        };
        delimited::write((0..rows).map(row), ',')
    }

    /// Shows a CSV file, which edits then go to.
    #[cfg(not(target_arch = "wasm32"))]
    fn open_dialog(&mut self, tx: &mut Tx) {
        tx.open_file(csv_files("Open File"), |s: &mut Self, picked, tx| {
            let Ok(Some(path)) = picked else { return };
            if let Err(e) = s.open_file(&path, tx) {
                s.trouble = Some(e);
            }
        });
    }

    /// Makes a table of the app's own from a CSV file, which is left alone from then on.
    #[cfg(not(target_arch = "wasm32"))]
    fn import(&mut self, tx: &mut Tx) {
        tx.open_file(csv_files("Import a Copy"), |s: &mut Self, picked, tx| {
            let Ok(Some(path)) = picked else { return };
            let (table, sheet) = match crate::files::Table::open(&path) {
                Ok(read) => read,
                Err(e) => {
                    s.trouble = Some(e);
                    return;
                }
            };
            let mut calc = crate::engine::Calc::default();
            calc.run(&sheet, crate::app::now_serial());
            let title = table.title();
            let title = title.rsplit_once('.').map_or(title.as_str(), |(t, _)| t);
            s.new_doc(title, crate::open::detached(&sheet, &calc), tx);
        });
    }

    /// Asks where a copy of the table should go.
    #[cfg(not(target_arch = "wasm32"))]
    fn save_as(&self, title: &str, ending: &str) -> rune::FileDialogOptions {
        let name = match self.doc().title.as_str() {
            "" => "Untitled",
            t => t
                .rsplit_once('.')
                .filter(|_| self.doc().is_file())
                .map_or(t, |(s, _)| s),
        };
        rune::FileDialogOptions {
            title: title.into(),
            file_name: Some(format!("{}.{ending}", name.replace(['/', ':'], "-"))),
            ..Default::default()
        }
    }

    /// Has the command line make a workbook or PDF, beside the window as it can take a moment.
    #[cfg(not(target_arch = "wasm32"))]
    fn export_as(&mut self, ending: &'static str, tx: &mut Tx) {
        self.save();
        let doc = self.doc();
        let table = match &doc.file {
            Some(f) => f.path.clone().into_os_string(),
            None => format!("@{}", doc.id).into(),
        };
        let title = if ending == "pdf" {
            "Export PDF"
        } else {
            "Export Excel"
        };
        let options = self.save_as(title, ending);
        tx.save_file(options, move |s: &mut Self, picked, _| {
            let Ok(Some(path)) = picked else { return };
            let path = match path.extension() {
                Some(e) if e.eq_ignore_ascii_case(ending) => path,
                _ => path.with_added_extension(ending),
            };
            let handle = s.handle.clone();
            let mut make = std::process::Command::new(match std::env::current_exe() {
                Ok(exe) => exe,
                Err(e) => return s.trouble = Some(format!("Couldn’t export: {e}")),
            });
            make.arg("export").arg("-o").arg(path).arg("--").arg(&table);
            std::thread::spawn(move || {
                let wrong = match make.output() {
                    Ok(o) if o.status.success() => return,
                    Ok(o) => String::from_utf8_lossy(&o.stderr).trim().to_string(),
                    Err(e) => e.to_string(),
                };
                if let Some(h) = handle {
                    h.update(move |app, _| app.trouble = Some(format!("Couldn’t export: {wrong}")));
                }
            });
        });
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn export(&mut self, tx: &mut Tx) {
        let options = self.save_as("Export CSV", "csv");
        let csv = self.csv();
        tx.save_file(options, move |_: &mut Self, picked, tx| {
            if let Ok(Some(path)) = picked
                && let Err(e) = std::fs::write(&path, csv)
            {
                tx.announce(format!("Couldn’t export: {e}"), rune::LiveRegion::Assertive);
            }
        });
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn csv_files(title: &str) -> rune::FileDialogOptions {
    let kinds = ["csv", "tsv", "tab", "psv", "txt"];
    rune::FileDialogOptions {
        title: title.into(),
        filters: vec![("Tables".into(), kinds.map(Into::into).to_vec())],
        ..Default::default()
    }
}

/// Adds `(id, title)` pairs to a menu, with a separator at each empty id.
fn add(menu: PopupMenu, items: &[(&str, &str)]) -> PopupMenu {
    items.iter().fold(menu, |m, (id, title)| {
        if id.is_empty() {
            m.separator()
        } else {
            m.item(PopupItem::new(*id, *title))
        }
    })
}

/// Adds the sort commands, which ask for the column when several are selected.
fn add_sorts(menu: PopupMenu, app: &App) -> PopupMenu {
    let sheet = app.sheet();
    let r = sheet.trim(app.sel().rect());
    let ways = [
        ("sort-up", "Sort Ascending"),
        ("sort-down", "Sort Descending"),
    ];
    if r.cols() == 1 {
        return add(menu, &ways);
    }
    ways.into_iter().fold(menu, |m, (id, title)| {
        let columns = (r.min.col..=r.max.col).map(|c| {
            let heading = Pos::new(c, 0);
            let mut name = format!("Column {}", col_name(c));
            if sheet.header && !sheet.input(heading).is_empty() {
                name = format!("{name} ({})", app.calc.display(sheet, heading));
            }
            PopupItem::new(format!("{id}:{c}"), name)
        });
        m.submenu(format!("{title} By"), PopupMenu::new().items(columns))
    })
}

pub fn cell_menu(app: &App) -> PopupMenu {
    let r = app.sel().rect();
    let rows = if r.rows() == 1 {
        "Delete Row".into()
    } else {
        format!("Delete {} Rows", r.rows())
    };
    let cols = if r.cols() == 1 {
        "Delete Column".into()
    } else {
        format!("Delete {} Columns", r.cols())
    };
    let hide = if r.cols() == 1 {
        "Hide Column".into()
    } else {
        format!("Hide {} Columns", r.cols())
    };
    let mut m = PopupMenu::new();
    if r.is_single()
        && let Some(lead) = app.lead(app.sel().active)
    {
        m = m
            .item(PopupItem::new("follow", format!("Go to {}", lead.name)))
            .separator();
    }
    let m = add(
        m,
        &[
            ("cut", "Cut"),
            ("copy", "Copy"),
            ("paste", "Paste"),
            ("", ""),
            ("row-above", "Insert Row Above"),
            ("row-below", "Insert Row Below"),
            ("col-left", "Insert Column Before"),
            ("col-right", "Insert Column After"),
            ("", ""),
        ],
    );
    let c = app.sel().active.col;
    let m = add_sorts(m, app).submenu("Filter", filter_menu(app, c));
    let m = add(m, &[("", ""), ("hide-cols", &hide)]);
    let m = add_columns(m, app);
    add(
        m,
        &[
            ("", ""),
            ("clear", "Clear Contents"),
            ("clear-style", "Clear Formatting"),
            ("delete-rows", &rows),
            ("delete-cols", &cols),
        ],
    )
}

pub fn format_menu(app: &App) -> PopupMenu {
    let now = app.shown_format();
    let item = |id: &str, title: &str, f: Format| PopupItem::new(id, title).checked(now == f);
    PopupMenu::new()
        .item(item("auto", "Automatic", Format::Auto))
        .item(item("number", "Number", Format::Number))
        .submenu("Currency", currency_menu(app))
        .item(item("percent", "Percent", Format::Percent))
        .item(item("date", "Date", Format::Date))
        .item(item("date-time", "Date and Time", Format::DateTime))
        .item(item("text", "Plain Text", Format::Text))
        .separator()
        .item(PopupItem::new("more-decimals", "More Decimals"))
        .item(PopupItem::new("fewer-decimals", "Fewer Decimals"))
}

/// The currencies to choose from: the ones at hand first, then the ones used most.
fn currency_menu(app: &App) -> PopupMenu {
    const COMMON: [&str; 14] = [
        "EUR", "USD", "GBP", "CHF", "JPY", "CNY", "CAD", "AUD", "SEK", "NOK", "DKK", "PLN", "INR",
        "BRL",
    ];
    let now = app.calc.value(app.sel().active).currency();
    let mut near = vec![app.currency()];
    for (_, c) in app.calc.values().iter().take(5_000) {
        if let Some(cur) = c.value.currency()
            && !near.contains(&cur)
        {
            near.push(cur);
        }
    }
    let common = COMMON.iter().filter_map(|c| Cur::new(c));
    let common: Vec<Cur> = common.filter(|c| !near.contains(c)).collect();
    let item = |cur: &Cur| {
        let title = match cur.symbol() {
            Some(s) => format!("{cur}  {s}"),
            None => cur.to_string(),
        };
        PopupItem::new(format!("currency:{cur}"), title).checked(now == Some(*cur))
    };
    PopupMenu::new()
        .items(near.iter().map(item))
        .separator()
        .items(common.iter().map(item))
}

/// What a column's filter can show: its values, or for many of them the ones like the active cell.
pub fn filter_menu(app: &App, col: u32) -> PopupMenu {
    const MOST: usize = 30;
    let sheet = app.sheet();
    let filter = sheet.filters.get(&col);
    let mut m = PopupMenu::new();
    // A value as filters keep it, and as the column shows it.
    let both = |row: u32| {
        let p = Pos::new(col, row);
        let kept = match app.calc.value(p) {
            Value::Text(s) => s.to_string(),
            _ if sheet.input(p).starts_with('=') => app.calc.plain(p),
            _ => sheet.input(p).to_string(),
        };
        (kept, app.calc.display(sheet, p))
    };
    let mut found: Vec<(String, String)> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for row in u32::from(sheet.header)..sheet.data().1 {
        let (kept, shown) = both(row);
        if seen.insert(kept.clone()) {
            found.push((kept, shown));
        }
        if found.len() > MOST {
            break;
        }
    }
    let title = |s: &str| {
        if s.trim().is_empty() {
            return "(Empty)".to_string();
        }
        let short: String = s.chars().take(40).collect();
        if short.len() < s.len() {
            format!("{short}…")
        } else {
            short
        }
    };
    if found.len() <= MOST {
        found.sort_by_key(|(_, shown)| shown.to_lowercase());
        m = m.items(found.iter().map(|(kept, shown)| {
            let on = filter.is_some_and(|f| f.op == Op::Is && f.values.contains(kept));
            PopupItem::new(format!("filter:{col}:{kept}"), title(shown)).checked(on)
        }));
    } else {
        let row = app.sel().active.row;
        if row >= u32::from(sheet.header) && row < sheet.data().1 {
            let (kept, shown) = both(row);
            let shown = title(&shown);
            m = m
                .item(PopupItem::new(
                    format!("filter:{col}:{kept}"),
                    format!("Only “{shown}”"),
                ))
                .item(PopupItem::new(
                    format!("filter-not:{col}:{kept}"),
                    format!("All but “{shown}”"),
                ));
        }
    }
    m = m
        .separator()
        .item(PopupItem::new(format!("unfilter:{col}"), "Show All").enabled(filter.is_some()));
    if sheet.filters.len() > 1 {
        m = m.item(PopupItem::new("filter-off", "Clear Every Filter"));
    }
    m
}

/// Commands on whole columns that only sometimes apply.
fn add_columns(mut m: PopupMenu, app: &App) -> PopupMenu {
    let sheet = app.sheet();
    if (0..sheet.cols()).any(|c| sheet.is_hidden(c)) {
        m = m.item(PopupItem::new("show-cols", "Show Hidden Columns"));
    }
    m = m.item(PopupItem::new("fit-cols", "Fit Column Width"));
    let title = match (sheet.freeze, app.sel().rect().max.col) {
        (0, 0) => "Keep Column A in View".into(),
        (0, c) => format!("Keep Columns A–{} in View", col_name(c)),
        (1, _) => "Keep Column A in View".into(),
        (n, _) => format!("Keep Columns A–{} in View", col_name(n - 1)),
    };
    m.item(PopupItem::new("freeze", title).checked(sheet.freeze > 0))
}

/// How numbers, dates and totals read, here and in the command line.
#[cfg(not(target_arch = "wasm32"))]
fn style_menu(app: &App) -> PopupMenu {
    let now = locale::current();
    let pick = |key: &'static str, options: &[(&str, &str)], on: &str| {
        let items = options
            .iter()
            .map(|(id, title)| PopupItem::new(format!("set-{key}:{id}"), *title).checked(*id == on))
            .collect::<Vec<_>>();
        PopupMenu::new()
            .items(items)
            .separator()
            .item(PopupItem::new(
                format!("set-{key}:system"),
                "As the System Does",
            ))
    };
    let numbers = ["1,234.56", "1.234,56", "1 234,56", "1’234.56"].map(|s| (s, s));
    let dates = locale::DATE_SAMPLES.map(|(s, _)| (s, s));
    let clocks = [("12", "2:30 PM"), ("24", "14:30")];
    let currencies: Vec<String> = [
        "EUR", "USD", "GBP", "CHF", "JPY", "CAD", "AUD", "SEK", "PLN",
    ]
    .map(String::from)
    .into_iter()
    .chain([app.currency().to_string()])
    .collect::<std::collections::BTreeSet<_>>()
    .into_iter()
    .collect();
    let currencies: Vec<(&str, &str)> = currencies.iter().map(|c| (&**c, &**c)).collect();
    PopupMenu::new()
        .submenu("Numbers", pick("numbers", &numbers, &now.number_sample()))
        .submenu("Dates", pick("dates", &dates, now.date_sample()))
        .submenu(
            "Clock",
            pick("clock", &clocks, if now.clock24 { "24" } else { "12" }),
        )
        .submenu(
            "Totals In",
            pick("currency", &currencies, app.currency().code()),
        )
}

pub fn total_menu() -> PopupMenu {
    add(
        PopupMenu::new(),
        &[
            ("sum", "Sum"),
            ("average", "Average"),
            ("count", "Count"),
            ("min", "Minimum"),
            ("max", "Maximum"),
        ],
    )
}

pub fn more_menu(app: &App) -> PopupMenu {
    let m = PopupMenu::new()
        .item(PopupItem::new("header", "Keep First Row in View").checked(app.sheet().header));
    let m = add_columns(m, app).separator();
    let m = add_sorts(m, app)
        .submenu("Filter", filter_menu(app, app.sel().active.col))
        .item(PopupItem::new("find", "Find in Table"))
        .separator();
    #[cfg(not(target_arch = "wasm32"))]
    let m = m
        .submenu("Numbers and Dates", style_menu(app))
        .separator()
        .item(PopupItem::new("open", "Open File…"))
        .item(PopupItem::new("import", "Import a Copy…"))
        .submenu(
            "Export",
            PopupMenu::new()
                .item(PopupItem::new("export-xlsx", "Excel…"))
                .item(PopupItem::new("export-pdf", "PDF…"))
                .item(PopupItem::new("export", "CSV…")),
        );
    let m = m
        .item(PopupItem::new("copy-csv", "Copy Table as CSV"))
        .separator();
    if app.doc().is_file() {
        return m
            .item(PopupItem::new("duplicate", "Copy into Tables"))
            .item(PopupItem::new("delete", "Close File"));
    }
    m.item(PopupItem::new("duplicate", "Duplicate Table"))
        .item(PopupItem::new("delete", "Delete Table").destructive(true))
}
