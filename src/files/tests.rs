use super::view::View;
use super::*;
use crate::engine::filter::Filter;
use crate::engine::{Rect, Splice};

/// A folder that goes away again.
struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("tables-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir.canonicalize().unwrap())
    }

    fn put(&self, name: &str, text: &str) -> PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, text).unwrap();
        path
    }

    fn get(&self, name: &str) -> String {
        std::fs::read_to_string(self.0.join(name)).unwrap_or_default()
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

fn run(table: &Table, sheet: &Sheet) -> Calc {
    let mut calc = Calc::default();
    calc.world = project::Settings::load(table.path.parent())
        .unwrap()
        .world(Some(table.path.clone()));
    calc.run(sheet, 46_377.5);
    calc
}

fn save(table: &mut Table, sheet: &Sheet) -> bool {
    let calc = run(table, sheet);
    table.save(sheet, &calc).unwrap()
}

const PRICES: &str = "name,currency,quantity,price,note\r\nAlpha,USD,10,4.70,\"a, b\"\r\nBeta,GBP,2,100,\r\nGamma,EUR,1,50.5,=x\r\n";

fn at(col: u32, row: u32) -> Pos {
    Pos::new(col, row)
}

#[test]
fn a_file_only_looked_at_is_never_written() {
    let dir = Dir::new("look");
    let path = dir.put("p.csv", PRICES);
    let (mut t, s) = Table::open(&path).unwrap();
    assert!(!save(&mut t, &s));
    assert_eq!(dir.get("p.csv"), PRICES);
    assert!(!dir.0.join("p.view.toml").exists());
}

#[test]
fn an_edit_is_the_only_difference() {
    let dir = Dir::new("edit");
    let path = dir.put("p.csv", PRICES);
    let (mut t, mut s) = Table::open(&path).unwrap();
    s.enter(at(3, 2), "£101.50");
    s.enter(at(0, 4), "Delta");
    s.enter(at(2, 4), "3");
    assert!(save(&mut t, &s));
    assert_eq!(
        dir.get("p.csv"),
        PRICES.replace("GBP,2,100", "GBP,2,101.50") + "Delta,,3,,\r\n"
    );
    assert!(!t.is_changed());
}

#[test]
fn formulas_and_looks_live_in_the_view() {
    let dir = Dir::new("view");
    let path = dir.put("p.csv", PRICES);
    let (mut t, mut s) = Table::open(&path).unwrap();
    s.enter(at(5, 0), "value");
    s.enter(at(5, 1), "=[@quantity]*[@price]");
    s.fill(Rect::cell(at(5, 1)), Rect::new(at(5, 1), at(5, 3)));
    s.enter(at(0, 4), "=\"Rows: \"&COUNTA(name)");
    s.enter(at(2, 5), "=SUM(quantity)");
    s.enter(at(7, 0), "=TODAY()-2");
    s.enter(at(2, 1), "=5+5");
    s.freeze = 1;
    s.set_width(0, 180.0);
    s.set_hidden(4, true);
    s.set_filter(1, Some(Filter::parse("!= GBP")));
    s.restyle(Rect::new(at(0, 5), at(3, 5)), |st| st.bold = true);
    save(&mut t, &s);
    assert_eq!(dir.get("p.csv"), PRICES, "the data hasn't changed");
    let text = dir.get("p.view.toml");
    for part in [
        "freeze = 1",
        "name = \"value\"\nformula = \"=[@quantity]*[@price]\"",
        "[below.2]\nquantity = \"=SUM(quantity)\"",
        "H1 = \"=TODAY()-2\"",
        "range = \"A+2:D+2\"\nbold = true",
        "filter = \"!= GBP\"",
    ] {
        assert!(text.contains(part), "{part}\n---\n{text}");
    }

    let (mut again, back) = Table::open(&path).unwrap();
    assert_eq!(back.cells(), s.cells());
    assert_eq!((back.freeze, back.widths()), (1, s.widths()));
    assert!(back.is_hidden(4));
    assert!(!save(&mut again, &back));

    // Another program adds a row: the column's formula covers it and the totals move down.
    dir.put("p.csv", &(PRICES.to_string() + "Delta,USD,4,2,\r\n"));
    let (t, s) = Table::open(&path).unwrap();
    let calc = run(&t, &s);
    assert_eq!(calc.display(&s, at(5, 4)), "$8.00");
    assert_eq!(calc.display(&s, at(2, 6)), "17");
    assert_eq!(s.input(at(2, 1)), "=5+5");

    // It changes a cell a formula was behind: the file is right.
    dir.put("p.csv", &PRICES.replace("USD,10", "USD,11"));
    let (_, s) = Table::open(&path).unwrap();
    assert_eq!(s.input(at(2, 1)), "11");
}

#[test]
fn a_view_with_nothing_to_say_goes_away() {
    let dir = Dir::new("empty-view");
    let path = dir.put("p.csv", PRICES);
    let (mut t, mut s) = Table::open(&path).unwrap();
    s.freeze = 2;
    save(&mut t, &s);
    assert!(dir.0.join("p.view.toml").exists());
    s.freeze = 0;
    save(&mut t, &s);
    assert!(!dir.0.join("p.view.toml").exists());
}

#[test]
fn rows_and_columns_can_go_and_move() {
    let dir = Dir::new("splice");
    let path = dir.put("p.csv", PRICES);
    let (mut t, mut s) = Table::open(&path).unwrap();
    s.splice(Splice {
        cols: false,
        at: 2,
        count: -1,
    });
    s.splice(Splice {
        cols: true,
        at: 1,
        count: -1,
    });
    save(&mut t, &s);
    assert_eq!(
        dir.get("p.csv"),
        "name,quantity,price,note\r\nAlpha,10,4.70,\"a, b\"\r\nGamma,1,50.5,=x\r\n"
    );
}

#[test]
fn a_european_file_keeps_its_commas() {
    let dir = Dir::new("eu");
    let text = "datum;bedrag_eur\n21/12/2026;1.234,56\n22/12/2026;-5,00\n";
    let path = dir.put("b.csv", text);
    let (mut t, mut s) = Table::open(&path).unwrap();
    let calc = run(&t, &s);
    assert_eq!(calc.display(&s, at(1, 1)), "€1,234.56");
    assert_eq!(calc.display(&s, at(0, 1)), "Dec 21, 2026");
    s.enter(at(1, 2), "7.25");
    s.enter(at(0, 2), "2027-01-02");
    save(&mut t, &s);
    assert_eq!(
        dir.get("b.csv"),
        "datum;bedrag_eur\n21/12/2026;1.234,56\n02/01/2027;7,25\n"
    );
}

#[test]
fn formulas_read_other_files_and_catch_circles() {
    let dir = Dir::new("books");
    dir.put(".tables.toml", "currency = \"EUR\"\nrates = \"fx.csv\"\n");
    dir.put(
        "fx.csv",
        "date,currency,units_per_eur\n2026-12-01,USD,1.25\n",
    );
    dir.put("other.csv", "name,price_usd\nAlpha,5\nBeta,7\n");
    dir.put("a.csv", "x\n1\n");
    dir.put("a.view.toml", "[cells]\nC1 = \"='b.csv'!C1\"\n");
    dir.put("b.csv", "x\n1\n");
    dir.put("b.view.toml", "[cells]\nC1 = \"='a.csv'!C1\"\n");
    let path = dir.put("p.csv", PRICES);
    let (t, mut s) = Table::open(&path).unwrap();
    for (i, f) in [
        "=SUM('other.csv'!price_usd)",
        "='other.csv'!B2",
        "=other.csv!B2+SUM(other.csv!price_usd)",
        "=XLOOKUP(\"Beta\",'other.csv'!A:A,'other.csv'!B:B)",
        "=FX(\"USD\",\"EUR\",DATE(2026,12,3))",
        "='missing.csv'!A1",
        "='a.csv'!C1",
    ]
    .iter()
    .enumerate()
    {
        s.enter(at(8, i as u32), f);
    }
    let calc = run(&t, &s);
    let shown: Vec<String> = (0..7).map(|r| calc.display(&s, at(8, r))).collect();
    assert_eq!(
        shown,
        [
            "$12.00", "$5.00", "$17.00", "$7.00", "0.8", "#REF!", "#CIRC!"
        ]
    );
}

#[test]
fn a_mistake_in_the_view_is_named_and_nothing_is_overwritten() {
    let dir = Dir::new("bad-view");
    let path = dir.put("p.csv", PRICES);
    dir.put("p.view.toml", "freze = 1\n");
    let e = Table::open(&path).unwrap_err();
    assert!(e.contains("freze") && e.contains("p.view.toml"), "{e}");
}

#[test]
fn views_read_back_as_written() {
    let text = "freeze = 2\n\n[[column]]\nname = \"a b\"\nformat = \"currency\"\ncurrency = \"EUR\"\ndecimals = 2\n\n[below.1]\n\"a b\" = \"=SUM([a b])\"\n\n[formulas.B2]\nformula = \"=1+1\"\nvalue = \"2\"\n";
    let v = View::parse(text).unwrap();
    assert_eq!(View::parse(&v.toml()).unwrap(), v);
    assert_eq!(v.toml(), text);
}

/// References to rows under the data follow them when another program adds rows; those to other
/// files, and braces in text, stay as they are.
#[test]
fn a_look_reads_rows_under_the_data_wherever_they_go() {
    let dir = Dir::new("dressed");
    let path = dir.put("p.csv", PRICES);
    dir.put("q.csv", PRICES);
    let view = "title = \"Prices\"\naccent = \"teal\"\nstripes = true\nlines = false\n\n\
        [[card]]\nlabel = \"Total\"\nvalue = \"={C+2}\"\nnote = \"=\\\"{C+2}\\\"&COUNT(quantity)\"\n\n\
        [[card]]\nlabel = \"Far\"\nvalue = \"=q.csv!C9\"\n\n\
        [[chart]]\ntitle = \"All\"\nkind = \"bars\"\nlabels = \"name\"\nvalues = [\"quantity\"]\n\n\
        [[column]]\nname = \"currency\"\ntitle = \"In\"\nshow = \"badges\"\n\n\
        [column.badges]\nEUR = \"green\"\n\n\
        [below.2]\nquantity = \"=SUM(quantity)\"\n";
    dir.put("p.view.toml", view);
    let (mut t, mut s) = Table::open(&path).unwrap();
    assert_eq!(s.look.cards[0].value, "=C6");
    s.set_width(0, 120.0);
    save(&mut t, &s);
    let text = dir.get("p.view.toml");
    for part in [
        "value = \"={C+2}\"",
        "=q.csv!C9",
        "accent = \"teal\"",
        "lines = false",
        "EUR = \"green\"",
    ] {
        assert!(text.contains(part), "{part}\n---\n{text}");
    }
    dir.put("p.csv", &(PRICES.to_string() + "Delta,USD,4,2,\r\n"));
    let (t, s) = Table::open(&path).unwrap();
    let top = run(&t, &s).top;
    let shown = |i: usize| {
        (
            top.cards[i].value.shown(None, false),
            top.cards[i].note.shown(None, false),
        )
    };
    assert_eq!(shown(0), ("17".into(), "{C+2}4".into()));
    assert_eq!(s.look.cards[1].value, "=q.csv!C9");
    assert_eq!(top.plots[0].labels, ["Alpha", "Beta", "Gamma", "Delta"]);
    assert_eq!(top.plots[0].values, [[10.0, 2.0, 1.0, 4.0]]);
    assert_eq!(top.badges[&1]["eur"], crate::engine::Tint::Green);
}

/// A date from another file is still a date, in a cell, on a card and under a chart.
#[test]
fn dates_from_other_files_stay_dates() {
    let dir = Dir::new("fardates");
    dir.put("h.csv", "date,worth\n2026-10-05,5\n2026-11-05,7\n");
    let path = dir.put("p.csv", PRICES);
    dir.put(
        "p.view.toml",
        "[[card]]\nlabel = \"Last\"\nvalue = \"=MAX(h.csv!date)\"\n\n\
         [[chart]]\ntitle = \"Over time\"\nkind = \"line\"\nlabels = \"=VSTACK(h.csv!date,DATE(2026,12,5))\"\nvalues = [\"=VSTACK(h.csv!worth,9)\"]\n\n\
         [cells]\nH1 = \"=h.csv!A2\"\n",
    );
    let (t, s) = Table::open(&path).unwrap();
    let calc = run(&t, &s);
    assert_eq!(calc.display(&s, at(7, 0)), "Oct 5, 2026");
    assert_eq!(calc.top.cards[0].value.shown(None, false), "Nov 5, 2026");
    assert_eq!(
        calc.top.plots[0].labels,
        ["Oct 5, 2026", "Nov 5, 2026", "Dec 5, 2026"]
    );
    assert_eq!(calc.top.plots[0].at.len(), 3);
}

/// Every CSV file named in `TABLES_CHECK`, a list of paths, opens and saves unchanged.
#[test]
fn files_given_come_back_byte_for_byte() {
    let Some(list) = std::env::var_os("TABLES_CHECK") else {
        return;
    };
    let mut n = 0;
    for path in std::fs::read_to_string(list).unwrap().lines() {
        let path = Path::new(path);
        let (t, s) = Table::open(path).unwrap();
        let calc = run(&t, &s);
        let (bytes, view) = t.contents(&s, &calc);
        assert!(bytes == std::fs::read(path).unwrap(), "{}", path.display());
        assert!(view.is_empty(), "{}: {}", path.display(), view.toml());
        n += 1;
    }
    println!("{n} files unchanged");
}

#[test]
fn years_can_name_columns() {
    let head = |s: &str| has_header(&Csv::read(s.as_bytes(), None).unwrap());
    assert!(head("region,2024,2025,2026\nNorth,12,14,9\n"));
    assert!(head(",BJ2021/22,2023,2024\nRevenue,1,2,3\n"));
    assert!(head("film,year\nAmelie,2001\n"));
    assert!(!head("Amelie,2001\nDelicatessen,1991\n"));
    assert!(!head("2024,5,6\n2025,7,8\n"));
}
