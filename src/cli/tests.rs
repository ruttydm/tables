use std::cell::RefCell;
use std::path::PathBuf;

use super::*;

thread_local! {
    static PRINTED: RefCell<String> = RefCell::default();
}

/// Takes what a command would have printed.
pub fn printed(s: &str) {
    PRINTED.with_borrow_mut(|p| p.push_str(s));
}

struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("tables-cli-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        let d = Self(dir);
        d.put(".tables.toml", "currency = \"EUR\"\nrates = \"fx.csv\"\n");
        d.put(
            "fx.csv",
            "date,currency,units_per_eur\n2026-01-02,USD,1.25\n2026-01-02,GBP,0.8\n2026-02-02,USD,1.0\n",
        );
        d.put(
            "p.csv",
            "date,name,currency,amount,amount_eur\n\
             2026-01-05,Alpha,USD,100.00,80.00\n\
             2026-01-06,Beta,GBP,8.00,10.00\n\
             2026-02-03,Alpha,USD,50.00,45.00\n\
             2026-02-04,\"Gamma, Inc\",EUR,5.00,5.00\n",
        );
        d
    }

    fn put(&self, name: &str, text: &str) {
        std::fs::write(self.0.join(name), text).unwrap();
    }

    fn get(&self, name: &str) -> String {
        std::fs::read_to_string(self.0.join(name)).unwrap_or_default()
    }

    /// Runs a command on a file here. `FILE` stands for its path.
    fn run(&self, line: &[&str]) -> (Done, String) {
        let args: Vec<String> = line
            .iter()
            .map(|a| {
                if a.ends_with(".csv") {
                    self.0.join(a).to_string_lossy().into_owned()
                } else {
                    a.to_string()
                }
            })
            .collect();
        PRINTED.with_borrow_mut(String::clear);
        let done = start(&args);
        (done, PRINTED.with_borrow_mut(std::mem::take))
    }

    fn ok(&self, line: &[&str]) -> String {
        let (done, text) = self.run(line);
        assert_eq!(done, Ok(0), "{line:?}\n{text}");
        text
    }

    fn json(&self, line: &[&str]) -> serde_json::Value {
        let text = self.ok(line);
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("{e}\n{text}"))
    }

    fn fails(&self, line: &[&str]) -> String {
        let (done, text) = self.run(line);
        done.expect_err(&format!("{line:?} worked: {text}"))
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

#[test]
fn show_picks_orders_and_converts() {
    let d = Dir::new("show");
    let j = d.json(&[
        "show",
        "p.csv",
        "--where",
        "currency=USD",
        "--sort",
        "-amount",
        "--in",
        "EUR",
        "--json",
        "--cols",
        "name,amount",
    ]);
    assert_eq!(j["matched"], 2);
    assert_eq!(j["rows"][0]["row"], 2);
    assert_eq!(j["rows"][0]["amount"], 100);
    assert_eq!(
        j["rows"][0]["amount in EUR"],
        serde_json::json!({"amount": 80, "rate": 0.8, "rate_date": "2026-01-02"})
    );
    assert_eq!(j["rows"][1]["amount in EUR"]["amount"], 50);
    let text = d.ok(&["show", "p.csv", "--limit", "1", "--in", "EUR"]);
    assert!(
        text.contains("amount in EUR") && text.contains("€80.00"),
        "{text}"
    );
    assert!(text.contains("1 of 4 rows"), "{text}");
    assert_eq!(
        d.ok(&["show", "p.csv", "D2:D3", "--csv"]),
        "amount\n100\n8\n"
    );
    assert!(
        d.fails(&["show", "p.csv", "--cols", "nope"])
            .contains("amount_eur")
    );
    assert!(
        d.fails(&["show", "p.csv", "--colz", "x"])
            .contains("--cols")
    );
}

#[test]
fn sum_keeps_currencies_apart_and_says_which_rates_it_used() {
    let d = Dir::new("sum");
    let j = d.json(&["sum", "p.csv", "amount", "--in", "EUR", "--json"]);
    assert_eq!(j["totals"].as_array().unwrap().len(), 3);
    assert_eq!(j["total"]["amount"], 145);
    let text = d.ok(&["sum", "p.csv", "amount", "--by", "name", "--in", "EUR"]);
    for part in [
        "$150.00",
        "£8.00",
        "Total",
        "€145.00",
        "each row’s date",
        "1 USD = 0.8–1 EUR",
    ] {
        assert!(text.contains(part), "{part}\n{text}");
    }
}

#[test]
fn calc_uses_names_and_reports_errors() {
    let d = Dir::new("calc");
    assert_eq!(d.ok(&["calc", "p.csv", "=SUM(amount_eur)"]), "€140.00\n");
    assert_eq!(
        d.ok(&["calc", "p.csv", "SUMIN(\"EUR\",amount,date)"]),
        "€145.00\n"
    );
    let (done, text) = d.run(&["calc", "p.csv", "=SUM(amount)"]);
    assert_eq!(done, Ok(1));
    assert!(
        text.contains("#CUR!") && text.contains("mixes currencies"),
        "{text}"
    );
    assert_eq!(d.ok(&["calc", "=1+2"]), "3\n");
    assert_eq!(
        d.ok(&["calc", "p.csv", "=UNIQUE(name)"]),
        "Alpha\nBeta\nGamma, Inc\n"
    );
}

#[test]
fn set_changes_one_cell_and_asks_before_many() {
    let d = Dir::new("set");
    let before = d.get("p.csv");
    let e = d.fails(&["set", "p.csv", "amount=1", "--where", "name=Alpha"]);
    assert!(e.contains("--all") && e.contains("row 4"), "{e}");
    d.ok(&[
        "set",
        "p.csv",
        "amount=1",
        "--where",
        "name=Alpha",
        "--all",
        "--dry-run",
    ]);
    assert_eq!(d.get("p.csv"), before);
    let text = d.ok(&["set", "p.csv", "amount=9.5", "--where", "name=Beta"]);
    assert!(text.contains("D3 amount (Beta): 8.00 → 9.50"), "{text}");
    assert_eq!(d.get("p.csv"), before.replace("GBP,8.00", "GBP,9.50"));
    d.ok(&["set", "p.csv", "D3=8.00"]);
    assert_eq!(d.get("p.csv"), before);
    assert!(d.fails(&["set", "p.csv", "amount=1"]).contains("--where"));
    // An amount in another currency says so in the row's currency column.
    d.ok(&["set", "p.csv", "amount=USD 7", "--where", "name=Beta"]);
    assert_eq!(d.get("p.csv"), before.replace("GBP,8.00", "USD,7.00"));
}

#[test]
fn rows_and_columns_come_and_go() {
    let d = Dir::new("rows");
    let before = d.get("p.csv");
    d.ok(&["column", "p.csv", "half", "--formula", "=[@amount]/2"]);
    d.ok(&["set", "p.csv", "D6==SUM(amount_eur)"]);
    assert_eq!(d.get("p.csv"), before, "formulas stay out of the data");
    d.ok(&[
        "add",
        "p.csv",
        "name=Delta",
        "currency=USD",
        "amount=4",
        "date=2026-02-05",
    ]);
    assert_eq!(
        d.get("p.csv"),
        before.clone() + "2026-02-05,Delta,USD,4.00,\n"
    );
    let j = d.json(&["show", "p.csv", "--json"]);
    assert_eq!(
        j["rows"][4]["half"], 2,
        "the column's formula covers the new row"
    );
    assert_eq!(
        j["rows"][5]["amount"], 140,
        "the total is still under the data"
    );
    d.ok(&["delete", "p.csv", "6"]);
    assert_eq!(d.get("p.csv"), before);
    d.ok(&["sort", "p.csv", "amount_eur"]);
    assert!(d.get("p.csv").lines().nth(1).unwrap().contains("Gamma"));
}

#[test]
fn new_files_start_from_their_headings() {
    let d = Dir::new("new");
    d.ok(&["new", "trips.csv", "date", "place", "cost_eur"]);
    d.ok(&[
        "add",
        "trips.csv",
        "date=2026-12-21",
        "place=Ghent",
        "cost_eur=€12.5",
    ]);
    assert_eq!(
        d.get("trips.csv"),
        "date,place,cost_eur\n2026-12-21,Ghent,12.5\n"
    );
    assert!(d.fails(&["new", "trips.csv", "x"]).contains("already"));
}

#[test]
fn check_finds_what_does_not_add_up() {
    let d = Dir::new("check");
    let (done, text) = d.run(&["check", "p.csv"]);
    assert_eq!(done, Ok(0), "{text}");
    assert!(
        text.contains("E4 amount_eur") && text.contains("-10% off"),
        "{text}"
    );
    assert_eq!(d.run(&["check", "p.csv", "--strict"]).0, Ok(1));
    d.put("bad.csv", "a,a,n\n1,2,3\n1,2,3\n1,2,x\n1,2,3\n1,2,3\n");
    let (_, text) = d.run(&["check", "bad.csv"]);
    assert!(
        text.contains("also called") && text.contains("isn’t a number"),
        "{text}"
    );
    d.ok(&["set", "p.csv", "H1==SUM(amount)"]);
    let (done, text) = d.run(&["check", "p.csv"]);
    assert_eq!(done, Ok(1), "{text}");
}

/// A sheet can be sound while what stands above it isn't.
#[test]
fn check_reads_cards_and_charts_too() {
    let d = Dir::new("checktop");
    d.put("q.csv", "year,left\n2030,5\n2031,7\n");
    d.ok(&["card", "q.csv", "Best", "=MAX(left)"]);
    assert_eq!(d.run(&["check", "q.csv"]).0, Ok(0));
    d.ok(&["card", "q.csv", "Later", "=XLOOKUP(2040,year,left)"]);
    d.ok(&[
        "chart", "q.csv", "Left", "--kind", "bars", "--labels", "year", "--values", "=1/0",
    ]);
    let (done, text) = d.run(&["check", "q.csv"]);
    assert_eq!(done, Ok(1), "{text}");
    assert!(text.contains("card \"Later\" is #N/A"), "{text}");
    assert!(text.contains("chart \"Left\" can’t be drawn"), "{text}");

    // Years kept as text are still found by a year, and a chart of nothing is worth a word.
    d.put("t.csv", "year,left\n2030,5\n2031,7\n");
    d.ok(&["column", "t.csv", "year", "--format", "text"]);
    let sums = |y: &str| format!("=SUMIFS(left,year,\"{y}\")");
    d.ok(&["card", "t.csv", "In 2031", &sums("2031")]);
    d.ok(&[
        "chart",
        "t.csv",
        "Left",
        "--kind",
        "bars",
        "--labels",
        "year",
        "--values",
        &sums("2040"),
    ]);
    let j = d.json(&["calc", "t.csv", &sums("2031"), "--json"]);
    assert_eq!(j["value"], 7.0, "{j}");
    let (_, text) = d.run(&["check", "t.csv"]);
    assert!(text.contains("chart \"Left\" holds only zeros"), "{text}");
}

#[test]
fn diff_compares_rows_not_lines() {
    let d = Dir::new("diff");
    d.put("old.csv", "id,name,price\n1,a,5\n2,b,6\n3,c,7\n");
    d.put("new.csv", "id,price,name,note\n3,7,c,\n1,5.5,a,\n4,8,d,x\n");
    let j = d.json(&["diff", "old.csv", "new.csv", "--json"]);
    assert_eq!(j["changed"].as_array().unwrap().len(), 1);
    assert_eq!(j["changed"][0]["from"], "5");
    assert_eq!(j["changed"][0]["row"], 3);
    assert_eq!(j["added"][0]["row"], 4);
    assert_eq!(j["removed"][0][1], "b");
    assert_eq!(j["order_changed"], true);
    assert_eq!(j["columns_added"][0], "note");
}

#[test]
fn rows_without_ids_are_matched_by_what_they_say() {
    let d = Dir::new("diff-rows");
    d.put("old.csv", "a,b,c\nx,1,1\nx,1,1\ny,2,2\nz,3,3\n");
    d.put("new.csv", "a,b,c\nx,1,1\nn,9,9\nx,1,1\ny,2,5\nz,3,3\n");
    let j = d.json(&["diff", "old.csv", "new.csv", "--json"]);
    assert_eq!(j["changed"].as_array().unwrap().len(), 1, "{j}");
    assert_eq!(j["changed"][0]["to"], "5");
    assert_eq!(j["added"][0]["row"], 3);
}

#[test]
fn every_command_has_help_and_unknown_ones_say_so() {
    let d = Dir::new("help");
    for c in COMMANDS {
        assert!(d.ok(&["help", c.name]).contains("Examples:"), "{}", c.name);
        assert!(d.ok(&[c.name, "--help"]).contains(c.about));
        for e in c.examples {
            assert!(e.starts_with("tables "), "{e}");
        }
    }
    assert!(d.fails(&["shwo"]).contains("tables help"));
    assert!(wants(&["shwo".into()]) && !wants(&["--behind".into()]) && !wants(&[]));
    assert!(!wants(&["prices.csv".into()]));
}

/// A column told to be euros shows euros, whatever its formula multiplied or looked up, and a
/// heading such as `nw2031` in another file is found though it reads like a cell.
#[test]
fn a_money_columns_results_are_money() {
    let d = Dir::new("money-results");
    std::fs::write(d.0.join("far.csv"), "who,nw2031\na,1000\nb,2500\n").unwrap();
    std::fs::write(d.0.join("d.csv"), "who,times\na,1.20\nb,2.00\n").unwrap();
    for (name, formula) in [
        ("worth", "=SUMIFS('far.csv'!nw2031,'far.csv'!who,[@who])"),
        ("more", "=[@worth]*[@times]"),
    ] {
        d.ok(&[
            "column",
            "d.csv",
            name,
            "--formula",
            formula,
            "--format",
            "currency",
            "--currency",
            "EUR",
        ]);
    }
    let shown = d.ok(&["show", "d.csv"]);
    for s in ["€1,000", "€2,500", "€1,200", "€5,000"] {
        assert!(shown.contains(s), "{s} in\n{shown}");
    }
}

#[test]
fn results_follow_their_columns_format() {
    let d = Dir::new("formats");
    std::fs::write(
        d.0.join("d.csv"),
        "what,due,part\na,2026-03-01,\nb,2026-05-01,\n",
    )
    .unwrap();
    d.ok(&[
        "column",
        "d.csv",
        "share",
        "--formula",
        "=1/4",
        "--format",
        "percent",
    ]);
    d.ok(&[
        "column",
        "d.csv",
        "days",
        "--formula",
        "=[@due]-DATE(2026,2,1)",
        "--format",
        "number",
    ]);
    d.ok(&[
        "column",
        "d.csv",
        "last",
        "--formula",
        "=MAX(due)",
        "--format",
        "date",
    ]);
    d.ok(&["set", "d.csv", "D5==1/4"]);
    let shown = d.ok(&["show", "d.csv"]);
    for s in ["25%", " 28", " 89", "0.25"] {
        assert!(shown.contains(s), "{s} in\n{shown}");
    }
    assert_eq!(shown.matches("May 1, 2026").count(), 3, "{shown}");
}

#[test]
fn a_table_is_dressed_from_the_command_line() {
    let d = Dir::new("dress");
    let before = d.get("p.csv");
    d.ok(&["set", "p.csv", "B+2=Total", "E+2==SUM(amount_eur)"]);
    d.ok(&[
        "look",
        "p.csv",
        "--title",
        "Payments",
        "--accent",
        "blue",
        "--stripes",
        "on",
        "--lines",
        "off",
        "--freeze",
        "1",
    ]);
    d.ok(&[
        "style", "p.csv", "A+2:E+2", "--bold", "--fill", "accent", "--line", "above",
    ]);
    d.ok(&[
        "card", "p.csv", "In all", "={E+2}", "--note", "euros", "--color", "green",
    ]);
    d.ok(&[
        "chart",
        "p.csv",
        "By day",
        "--kind",
        "line",
        "--labels",
        "date",
        "--values",
        "amount_eur",
    ]);
    d.ok(&[
        "column",
        "p.csv",
        "currency",
        "--badges",
        "EUR=green,USD=blue",
        "--title",
        "In",
    ]);
    d.ok(&["column", "p.csv", "amount_eur", "--show", "bars"]);
    let view = d.get("p.view.toml");
    for part in [
        "freeze = 1",
        "title = \"Payments\"",
        "accent = \"blue\"",
        "stripes = true",
        "lines = false",
        "value = \"={E+2}\"",
        "kind = \"line\"",
        "show = \"bars\"",
        "range = \"A+2:E+2\"",
        "line = \"above\"",
    ] {
        assert!(view.contains(part), "{part}\n---\n{view}");
    }
    assert_eq!(d.get("p.csv"), before, "the data hasn't changed");
    // The same again changes one card, not adds a second.
    d.ok(&["card", "p.csv", "In all", "--note", "none"]);
    assert_eq!(d.get("p.view.toml").matches("[[card]]").count(), 1);
    d.ok(&["card", "p.csv", "In all", "--remove"]);
    d.ok(&["chart", "p.csv", "By day", "--remove"]);
    let view = d.get("p.view.toml");
    assert!(!view.contains("[[card]]") && !view.contains("[[chart]]"));
    assert!(
        d.fails(&["look", "p.csv", "--accent", "mauve"])
            .contains("mauve")
    );
    assert!(
        d.fails(&[
            "chart", "p.csv", "X", "--labels", "nmae", "--values", "amount"
        ])
        .contains("nmae")
    );
    assert!(d.fails(&["card", "p.csv", "Nothing"]).contains("formula"));
}

#[test]
fn a_column_with_choices_takes_only_those() {
    let d = Dir::new("choices");
    d.ok(&["column", "p.csv", "name", "--choices", "Alpha,Beta,Gamma"]);
    let e = d.fails(&["set", "p.csv", "name=Delta", "--where", "amount=8"]);
    assert!(e.contains("Alpha, Beta, Gamma"), "{e}");
    d.ok(&["set", "p.csv", "name=gamma", "--where", "amount=8"]);
    assert!(d.get("p.csv").contains(",Gamma,GBP"), "as the list has it");
    assert!(d.fails(&["add", "p.csv", "name=Delta"]).contains("Delta"));
    let found = d.ok(&["check", "p.csv"]);
    assert!(found.contains("isn’t one of Alpha, Beta, Gamma"), "{found}");
    d.ok(&["column", "p.csv", "name", "--choices", "none"]);
    d.ok(&["set", "p.csv", "name=Delta", "--where", "amount=8"]);
    assert_eq!(d.get("p.view.toml"), "");
}

#[test]
fn rules_and_links_are_kept_and_checked() {
    let d = Dir::new("rules");
    d.ok(&[
        "rule", "p.csv", "--on", "name", "--when", "= Alpha", "--fill", "red", "--row",
    ]);
    d.ok(&[
        "rule", "p.csv", "--on", "E2:E5", "--when", "=E2>20", "--bold",
    ]);
    // The same test again changes the rule.
    d.ok(&[
        "rule", "p.csv", "--on", "name", "--when", "= Alpha", "--fill", "blue", "--row",
    ]);
    let all = d.ok(&["rule", "p.csv"]);
    assert_eq!(all.lines().count(), 2, "{all}");
    assert!(
        all.contains("name = Alpha: blue fill, the whole row"),
        "{all}"
    );
    assert!(all.contains("E2:E5 =E2>20: bold"), "{all}");
    let s = source::Source::open(&d.0.join("p.csv").to_string_lossy()).unwrap();
    let rows: Vec<u32> = s.calc.top.rows.keys().copied().collect();
    assert_eq!(rows, [1, 3]);
    let cells: Vec<String> = s.calc.top.cells.keys().map(|p| p.to_string()).collect();
    assert_eq!(cells, ["E2", "E4"], "each row reads its own cells");
    d.ok(&["rule", "p.csv", "--remove", "1"]);
    assert_eq!(d.ok(&["rule", "p.csv"]).lines().count(), 1);
    assert!(
        d.fails(&["rule", "p.csv", "--on", "name"])
            .contains("--when")
    );
    d.ok(&["card", "p.csv", "Rates", "=1", "--link", "fx"]);
    assert!(!d.ok(&["check", "p.csv"]).contains("isn’t there"));
    d.ok(&["card", "p.csv", "Rates", "--link", "gone"]);
    assert!(
        d.ok(&["check", "p.csv"])
            .contains("links to gone, which isn’t there")
    );
}

#[test]
fn folders_are_written_in_the_project_and_leave_files_alone() {
    let d = Dir::new("folders");
    let file = |n: &str| d.0.join(n).canonicalize().unwrap();
    let sheets = |name: &str| {
        let all = crate::files::folders::read(&[d.0.join(".tables.toml")]).unwrap();
        (all.into_iter().find(|f| f.name == name)).map(|f| f.sheets)
    };
    d.ok(&["folder", "add", "Tables test one", "p.csv", "fx.csv"]);
    assert_eq!(
        sheets("Tables test one").unwrap(),
        [file("p.csv"), file("fx.csv")]
    );
    assert!(
        d.get(".tables.toml")
            .starts_with("currency = \"EUR\"\nrates = \"fx.csv\"\n")
    );
    assert!(
        d.get(".tables.toml").contains("\n  \"p.csv\",\n"),
        "relative, a line for each"
    );
    // A file is in one folder, and one that is left empty goes.
    d.ok(&["folder", "add", "Tables test two", "p.csv"]);
    assert_eq!(sheets("Tables test one").unwrap(), [file("fx.csv")]);
    d.ok(&["folder", "add", "tables TEST two", "fx.csv"]);
    assert_eq!(sheets("Tables test one"), None);
    assert_eq!(sheets("Tables test two").unwrap().len(), 2);
    // The settings still read, folders and all.
    d.ok(&["sum", "p.csv", "amount_eur"]);
    assert!(
        d.fails(&["folder", "add", "Tables test two"])
            .contains("Which files")
    );
    assert!(
        d.fails(&["folder", "add", "X", "no.csv"])
            .contains("no file")
    );
    d.ok(&["folder", "remove", "Tables test two", "p.csv"]);
    assert_eq!(sheets("Tables test two").unwrap(), [file("fx.csv")]);
}

#[test]
fn a_snapshot_keeps_one_row_a_day_in_order() {
    let d = Dir::new("snapshot");
    assert!(d.fails(&["snapshot", "p.csv"]).contains("no cards"));
    d.ok(&["card", "p.csv", "Total", "=SUM(amount_eur)"]);
    d.ok(&["card", "p.csv", "Who", "Alpha"]);
    d.ok(&["snapshot", "p.csv", "--date", "2026-03-01"]);
    d.ok(&["snapshot", "p.csv", "--date", "2026-02-01"]);
    d.ok(&["card", "p.csv", "Rows", "=COUNTA(name)"]);
    d.ok(&["set", "p.csv", "amount_eur=6", "--where", "currency=EUR"]);
    d.ok(&["snapshot", "p.csv", "--date", "2026-03-01"]);
    assert_eq!(
        d.get("p.history.csv"),
        "date,Total,Rows\n2026-02-01,140\n2026-03-01,141,4\n"
    );
    // A chart draws it, and leaves out what wasn't noted yet.
    d.ok(&[
        "chart",
        "p.csv",
        "Over time",
        "--kind",
        "line",
        "--labels",
        "='p.history'!date",
        "--values",
        "='p.history'!Total",
        "--values",
        "='p.history'!Rows",
    ]);
    let s = source::Source::open(&d.0.join("p.csv").to_string_lossy()).unwrap();
    let plot = &s.calc.top.plots[0];
    assert_eq!(plot.error, None);
    assert_eq!(plot.values[0], [140.0, 141.0]);
    assert!(plot.values[1][0].is_nan() && plot.values[1][1] == 4.0);
    d.ok(&["card", "p.csv", "Total", "=1/0"]);
    assert!(
        d.fails(&["snapshot", "p.csv"])
            .contains("nothing was noted")
    );
}

#[test]
fn a_table_is_exported_with_its_formulas() {
    let d = Dir::new("export");
    d.ok(&["set", "p.csv", "E7==SUM(amount_eur)"]);
    d.ok(&["look", "p.csv", "--title", "Payments"]);
    let out = |n: &str| d.0.join(n).to_string_lossy().into_owned();
    d.ok(&["export", "p.csv", "-o", &out("x.xlsx")]);
    assert!(
        std::fs::read(d.0.join("x.xlsx"))
            .unwrap()
            .starts_with(b"PK")
    );
    d.ok(&["column", "p.csv", "name", "--hide"]);
    d.ok(&[
        "export",
        "p.csv",
        "-o",
        &out("x.txt.csv"),
        "--where",
        "currency=USD",
    ]);
    assert_eq!(
        d.get("x.txt.csv"),
        "date,currency,amount,amount_eur\n2026-01-05,USD,100,80\n2026-02-03,USD,50,45\n"
    );
    assert!(
        d.fails(&["export", "p.csv", "-o", "p.doc"])
            .contains(".xlsx")
    );
    assert!(
        d.fails(&["export", "p.csv", "-o", "p.csv"])
            .contains("itself")
    );
}
