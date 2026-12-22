//! Looking for text inside the open table.

use rune::{TextEdit, Tx};

use crate::app::App;
use crate::engine::{Pos, Value};
use crate::grid;

pub const FIELD: &str = "find";

#[derive(Default)]
pub struct Find {
    pub input: TextEdit,
    /// The text `hits` are for. `None` once the table has changed.
    seen: Option<String>,
    /// The cells that show it, a row at a time.
    pub hits: Vec<Pos>,
}

impl Find {
    /// Has the table looked through again.
    pub fn stale(&mut self) {
        self.seen = None;
    }

    /// Which hit a cell is, counted from 1.
    pub fn place(&self, p: Pos) -> Option<usize> {
        self.hits.iter().position(|h| *h == p).map(|i| i + 1)
    }
}

impl App {
    pub fn open_find(&mut self, tx: &mut Tx) {
        let find = self.find.get_or_insert_default();
        let end = find.input.text.len();
        find.input.set_selection(0, end);
        tx.focus(FIELD, true);
    }

    pub fn close_find(&mut self, tx: &mut Tx) {
        self.find = None;
        tx.blur();
    }

    /// Looks again when what is typed or the table has changed. Runs every frame.
    pub fn poll_find(&mut self, tx: &mut Tx) {
        let Some(f) = &self.find else { return };
        if f.seen.as_ref() == Some(&f.input.text) {
            return;
        }
        let typed = f.seen.is_some() || f.hits.is_empty();
        let want = f.input.text.trim().to_lowercase();
        let mut hits = Vec::new();
        if !want.is_empty() {
            let (sheet, hidden) = (self.sheet(), self.calc.hidden());
            for (p, c) in self.calc.values() {
                if hidden.contains(p.row) || sheet.is_hidden(p.col) {
                    continue;
                }
                let found = match &c.value {
                    Value::Text(s) => s.to_lowercase().contains(&want),
                    Value::Empty => false,
                    // As shown here, or as kept: 1.234,56 and 1234.56.
                    _ => {
                        self.calc.display(sheet, *p).to_lowercase().contains(&want)
                            || sheet.input(*p).to_lowercase().contains(&want)
                    }
                };
                if found {
                    hits.push(*p);
                }
            }
            hits.sort_by_key(|p| (p.row, p.col));
        }
        let at = self.sel().active;
        let next = hits
            .iter()
            .find(|p| (p.row, p.col) >= (at.row, at.col))
            .or(hits.first())
            .copied();
        let f = self.find.as_mut().expect("checked above");
        f.seen = Some(f.input.text.clone());
        f.hits = hits;
        if typed && let Some(p) = next {
            self.select(p, p);
            grid::reveal(self, p, tx);
        }
    }

    /// Goes to the next cell that has the text, or the one before.
    pub fn find_next(&mut self, back: bool, tx: &mut Tx) {
        self.poll_find(tx);
        let Some(f) = &self.find else { return };
        let at = self.sel().active;
        let key = |p: &Pos| (p.row, p.col);
        let to = if back {
            f.hits
                .iter()
                .rev()
                .find(|p| key(p) < key(&at))
                .or(f.hits.last())
        } else {
            f.hits.iter().find(|p| key(p) > key(&at)).or(f.hits.first())
        };
        if let Some(p) = to.copied() {
            self.select(p, p);
            grid::reveal(self, p, tx);
        }
    }
}
