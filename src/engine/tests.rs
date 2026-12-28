use super::date;
use super::functions::FUNCTIONS;
use super::*;

/// Noon on Monday, 21 December 2026.
fn now() -> f64 {
    date::serial(2026, 12, 21) + 0.5
}

fn pos(a1: &str) -> Pos {
    parse::references(&format!("={a1}"))[0].0.rect().min
}

fn rect(a1: &str) -> Rect {
    parse::references(&format!("={a1}"))[0].0.rect()
}

fn sheet(cells: &[(&str, &str)]) -> Sheet {
    let mut s = Sheet::default();
    for (p, input) in cells {
        s.enter(pos(p), input);
    }
    s
}

fn calc(s: &Sheet) -> Calc {
    let mut c = Calc::default();
    c.run(s, now());
    c
}

fn shown(s: &Sheet, p: &str) -> String {
    calc(s).display(s, pos(p))
}

/// What a formula shows on its own, or beside a small table of data.
fn show(formula: &str) -> String {
    let s = sheet(&[
        ("A1", "Fruit"),
        ("B1", "Qty"),
        ("C1", "Price"),
        ("A2", "Apple"),
        ("B2", "3"),
        ("C2", "1.5"),
        ("A3", "Pear"),
        ("B3", "10"),
        ("C3", "2"),
        ("A4", "Apricot"),
        ("B4", "7"),
        ("C4", "0.25"),
        ("A5", "Plum"),
        ("C5", "4"),
        ("Z1", formula),
    ]);
    shown(&s, "Z1")
}

fn check(cases: &[(&str, &str)]) {
    let wrong: Vec<_> = cases
        .iter()
        .map(|(f, want)| (*f, *want, show(f)))
        .filter(|(_, want, got)| want != got)
        .collect();
    assert!(wrong.is_empty(), "(formula, expected, got): {wrong:#?}");
}

#[test]
fn spark_keeps_the_numbers_and_reads_as_blocks_in_text() {
    // Text and blanks in the range are left out, and errors come through.
    check(&[
        ("=SPARK(B1:B5)", "▁█▅"),
        ("=SPARK(A1:A5)", ""),
        ("=SPARK(2,2)", "▅▅"),
        ("=SPARK(B2:C2,1/0)", "#DIV/0!"),
        ("=SPARK(B2:B4)+1", "#VALUE!"),
        ("=IF(B2>1,SPARK(C2:C4),0)", "▆█▁"),
    ]);
    // A long run is thinned without losing its one spike or where it ends.
    let mut s = sheet(&[("B1", "=SPARK(A:A)")]);
    for r in 0..5000 {
        let n = match r {
            2503 => "90",
            4999 => "45",
            _ => "0",
        };
        s.enter(Pos::new(0, r), n);
    }
    let Value::Spark(ns) = calc(&s).value(pos("B1")) else {
        panic!("not a line");
    };
    assert!(ns.len() < 250 && ns.contains(&90.0), "{}", ns.len());
    assert_eq!(ns.last(), Some(&45.0));
}

#[test]
fn operators_follow_spreadsheet_precedence() {
    check(&[
        ("=1+2*3", "7"),
        ("=(1+2)*3", "9"),
        ("=-2^2", "4"),
        ("=2^3^2", "64"),
        ("=2^-1", "0.5"),
        ("=10-4-3", "3"),
        ("=50%*8", "4"),
        ("=1+2&3+4", "37"),
        ("=1&2=\"12\"", "TRUE"),
        ("=0.1+0.2=0.3", "TRUE"),
        ("=0.1+0.2", "0.3"),
        ("=\"a\"=\"A\"", "TRUE"),
        ("=\"say \"\"hi\"\"\"", "say \"hi\""),
        ("=1/3", "0.3333333333"),
        ("=B2<>B3", "TRUE"),
        ("=\"5\"+1", "6"),
    ]);
}

#[test]
fn errors_name_what_went_wrong() {
    check(&[
        ("=1/0", "#DIV/0!"),
        ("=A2+1", "#VALUE!"),
        ("=NOPE(1)", "#NAME?"),
        ("=nope", "#NAME?"),
        ("=SQRT(-1)", "#NUM!"),
        ("=1+", "#ERROR!"),
        ("=SUM(1,2", "#ERROR!"),
        ("=SUM(1/0,2)", "#DIV/0!"),
        ("=IFERROR(1/0,\"none\")", "none"),
        ("=VLOOKUP(\"Kiwi\",A2:C5,2,FALSE)", "#N/A"),
        ("=VLOOKUP(\"Pear\",A2:C5,4,FALSE)", "#REF!"),
        ("=AVERAGE(D1:D9)", "#DIV/0!"),
    ]);
}

#[test]
fn functions_match_known_results() {
    check(&[
        ("=SUM(B2:B5)", "20"),
        ("=SUM(B:B)", "20"),
        ("=sum(b2:b4, 5)", "25"),
        ("=AVERAGE(B2:B5)", "6.666666667"),
        ("=COUNT(A1:C5)", "7"),
        ("=COUNTA(A1:C5)", "14"),
        ("=COUNTBLANK(A1:C5)", "1"),
        ("=MEDIAN(C2:C5)", "1.75"),
        ("=MODE(1,2,2,3,3)", "2"),
        ("=STDEV(2,4,4,4,5,5,7,9)", "2.138089935"),
        ("=LARGE(C2:C5,2)", "2"),
        ("=SMALL(C2:C5,2)", "1.5"),
        ("=RANK(7,B2:B5)", "2"),
        ("=SUMPRODUCT(B2:B5,C2:C5)", "26.25"),
        ("=COUNTIF(A2:A5,\"ap*\")", "2"),
        ("=COUNTIF(B2:B5,\">=7\")", "2"),
        ("=COUNTIF(B2:B5,\"\")", "1"),
        ("=SUMIF(A2:A5,\"Pear\",C2:C5)", "2"),
        ("=SUMIF(B2:B5,\">3\")", "17"),
        ("=SUMIFS(B2:B5,A2:A5,\"a*\",C2:C5,\"<1\")", "7"),
        ("=AVERAGEIF(B2:B5,\">3\",C2:C5)", "1.125"),
        ("=MAXIFS(C2:C5,B2:B5,\"<8\")", "1.5"),
        ("=ROUND(1.005,2)", "1.01"),
        ("=ROUND(-2.5,0)", "-3"),
        ("=ROUND(1234.5,-2)", "1200"),
        ("=ROUNDUP(3.141,2)", "3.15"),
        ("=ROUNDDOWN(-3.149,2)", "-3.14"),
        ("=ROUNDUP(1.1*3,1)", "3.3"),
        ("=CEILING(7,5)", "10"),
        ("=FLOOR(0.3,0.1)", "0.3"),
        ("=INT(-1.5)", "-2"),
        ("=MOD(-3,5)", "2"),
        ("=LOG10(1000)", "3"),
        ("=LOG(8,2)", "3"),
        ("=IF(B2>2,\"yes\",\"no\")", "yes"),
        ("=IF(B2>5,1)", "FALSE"),
        ("=IF(TRUE,,2)", "0"),
        ("=IFS(B2>5,\"a\",B2>1,\"b\")", "b"),
        ("=SWITCH(B2,1,\"x\",3,\"y\",\"z\")", "y"),
        ("=AND(B2>1,B3>1)", "TRUE"),
        ("=OR(B2>5,NOT(TRUE))", "FALSE"),
        ("=ISBLANK(B5)", "TRUE"),
        ("=VLOOKUP(\"pear\",A2:C5,3,FALSE)", "2"),
        ("=HLOOKUP(\"Qty\",A1:C5,3,FALSE)", "10"),
        ("=XLOOKUP(\"Plum\",A2:A5,C2:C5)", "4"),
        ("=XLOOKUP(\"Kiwi\",A2:A5,C2:C5,\"?\")", "?"),
        ("=INDEX(A2:C5,2,3)", "2"),
        ("=INDEX(C2:C5,MATCH(\"Apricot\",A2:A5,0))", "0.25"),
        ("=CHOOSE(2,\"a\",\"b\")", "b"),
        ("=ROW(B7)", "7"),
        ("=COLUMN()", "26"),
        ("=ROWS(A2:C5)*COLUMNS(A2:C5)", "12"),
        ("=CONCAT(A2,\" \",B2)", "Apple 3"),
        ("=TEXTJOIN(\", \",TRUE,A2:A5)", "Apple, Pear, Apricot, Plum"),
        ("=LEFT(A2,2)&RIGHT(A2,1)", "Ape"),
        ("=MID(\"abcdef\",2,3)", "bcd"),
        ("=LEN(\"café\")", "4"),
        ("=PROPER(\"o'neil and SONS\")", "O'Neil And Sons"),
        ("=TRIM(\"  a   b \")", "a b"),
        ("=SUBSTITUTE(\"a-b-c\",\"-\",\"+\")", "a+b+c"),
        ("=FIND(\"P\",\"apPle\")", "3"),
        ("=SEARCH(\"P\",\"apPle\",3)", "3"),
        ("=TEXT(1234.5,\"$#,##0.00\")", "$1,234.50"),
        ("=TEXT(0.256,\"0.0%\")", "25.6%"),
        ("=TEXT(7,\"000\")", "007"),
        (
            "=TEXT(DATE(2026,3,9),\"dddd, mmmm d, yyyy\")",
            "Monday, March 9, 2026",
        ),
        ("=REPT(\"ab\",3)", "ababab"),
        ("=REPT(\"ab\",99999999)", "#VALUE!"),
    ]);
}

#[test]
fn dates_are_serial_numbers() {
    assert_eq!(
        date::serial(1900, 3, 1),
        61.0,
        "the serial Excel and Sheets agree on"
    );
    assert_eq!(date::serial(2024, 2, 29), 45351.0);
    check(&[
        ("=TODAY()", "Dec 21, 2026"),
        ("=NOW()", "Dec 21, 2026 12:00 PM"),
        ("=DATE(2024,2,29)", "Feb 29, 2024"),
        ("=DATE(2025,14,1)", "Feb 1, 2026"),
        ("=EDATE(DATE(2024,1,31),1)", "Feb 29, 2024"),
        ("=EOMONTH(DATE(2023,1,15),1)", "Feb 28, 2023"),
        ("=DATE(2026,12,25)-TODAY()", "4"),
        ("=TODAY()+4", "Dec 25, 2026"),
        ("=WEEKDAY(TODAY())", "2"),
        ("=WEEKDAY(TODAY(),2)", "1"),
        ("=NETWORKDAYS(DATE(2026,12,21),DATE(2027,1,3))", "10"),
        ("=NETWORKDAYS(DATE(2026,12,19),DATE(2026,12,21))", "1"),
        ("=YEAR(TODAY())*100+MONTH(TODAY())", "202612"),
    ]);
}

#[test]
fn loan_functions_match_published_figures() {
    // A 30-year, $400,000 mortgage at 6.5%.
    check(&[
        ("=PMT(6.5%/12,360,400000)", "-$2,528.27"),
        ("=PMT(0,10,1000)", "-$100.00"),
        ("=FV(5%,10,-100)", "$1,257.79"),
        ("=PV(5%,10,-100)", "$772.17"),
        ("=NPV(10%,-10000,3000,4200,6800)", "$1,188.44"),
    ]);
}

#[test]
fn every_listed_function_is_implemented() {
    assert!(
        FUNCTIONS.windows(2).all(|w| w[0].name < w[1].name),
        "autocomplete lists are in order"
    );
    let missing: Vec<_> = FUNCTIONS
        .iter()
        .map(|f| f.name)
        // `LET` wants a name first, and says so.
        .filter(|n| *n != "LET" && show(&format!("={n}(1,1,1)")) == "#NAME?")
        .collect();
    assert!(missing.is_empty(), "{missing:?}");
}

#[test]
fn typed_text_becomes_the_value_it_looks_like() {
    for (input, want) in [
        ("$1,200", "$1,200.00"),
        ("-$5.5", "-$5.50"),
        ("12.5%", "12.5%"),
        ("1,234.5", "1,234.5"),
        ("007", "007"),
        ("€1,200", "€1,200.00"),
        ("12.50 EUR", "€12.50"),
        ("-£3", "-£3.00"),
        ("CHF 5", "CHF 5.00"),
        ("1.234,56", "1.234,56"),
        ("12345678901234567890", "12345678901234567890"),
        ("'007", "007"),
        ("1e3", "1000"),
        ("true", "TRUE"),
        ("2026-03-09", "Mar 9, 2026"),
        ("3/9/26", "Mar 9, 2026"),
        ("9 March 2026", "Mar 9, 2026"),
        ("2026-02-30", "2026-02-30"),
        ("1,2", "1,2"),
        ("inf", "inf"),
        ("555-1234", "555-1234"),
        ("12345678901", "12345678901"),
    ] {
        assert_eq!(
            shown(&sheet(&[("A1", input)]), "A1"),
            want,
            "typing {input:?}"
        );
    }
    let mut s = sheet(&[]);
    s.restyle(rect("A1"), |st| st.format = Format::Percent);
    s.enter(pos("A1"), "5");
    assert_eq!(
        shown(&s, "A1"),
        "5%",
        "a bare number in a percent cell is a percentage"
    );
    s.restyle(rect("B1"), |st| st.format = Format::Text);
    s.enter(pos("B1"), "00501");
    assert_eq!(
        shown(&s, "B1"),
        "00501",
        "a text cell keeps a zip code's zeros"
    );
}

#[test]
fn results_take_the_format_of_what_they_total() {
    let s = sheet(&[
        ("A1", "$10"),
        ("A2", "$30"),
        ("A3", "=SUM(A1:A2)"),
        ("A4", "=A3*10%"),
        ("A5", "=A1/A2"),
        ("A6", "=COUNT(A1:A2)"),
        ("B1", "2026-12-25"),
        ("B2", "=B1+7"),
        ("B3", "=B2-B1"),
    ]);
    assert_eq!(shown(&s, "A3"), "$40.00");
    assert_eq!(shown(&s, "A4"), "$4.00", "through another formula");
    assert_eq!(
        shown(&s, "A5"),
        "0.3333333333",
        "dollars over dollars is a ratio"
    );
    assert_eq!(shown(&s, "A6"), "2");
    assert_eq!(shown(&s, "B2"), "Jan 1, 2027");
    assert_eq!(shown(&s, "B3"), "7");
}

#[test]
fn circular_formulas_say_so_and_others_still_compute() {
    let s = sheet(&[
        ("A1", "=B1"),
        ("B1", "=C1+1"),
        ("C1", "=A1"),
        ("D1", "=D1"),
        ("E1", "=F1+G1"),
        ("F1", "=G1"),
        ("G1", "2"),
    ]);
    for p in ["A1", "B1", "C1", "D1"] {
        assert_eq!(shown(&s, p), "#CIRC!", "{p}");
    }
    assert_eq!(shown(&s, "E1"), "4", "two paths to one cell is not a loop");
}

#[test]
fn a_very_long_chain_of_formulas_computes() {
    let mut s = Sheet::default();
    s.enter(Pos::new(0, 0), "1");
    // Entered so that evaluation meets the far end first.
    for r in 1..20_000 {
        s.enter(Pos::new(0, r), &format!("=A{r}+1"));
    }
    s.enter(Pos::new(1, 0), "=A20000");
    assert_eq!(calc(&s).value(Pos::new(1, 0)), Value::Num(20_000.0));
    let nested = format!("={}1{}", "(".repeat(5000), ")".repeat(5000));
    assert_eq!(
        show(&nested),
        "#ERROR!",
        "absurd nesting is refused, not a crash"
    );
}

#[test]
fn copied_formulas_shift_only_relative_references() {
    let shift = |f: &str| parse::shift_input(f, 1, 2);
    assert_eq!(shift("=A1+$A1+A$1+$A$1"), "=B3+$A3+B$1+$A$1");
    assert_eq!(shift("=SUM(A1:B2, C:C, 3:3)"), "=SUM(B3:C4, D:D, 5:5)");
    assert_eq!(shift("=\"A1\"&LOG10(A1)"), "=\"A1\"&LOG10(B3)");
    assert_eq!(parse::shift_input("=A1+B5", -1, 0), "=#REF!+A5");
}

#[test]
fn formulas_follow_inserted_and_deleted_rows() {
    let base = sheet(&[
        ("A1", "1"),
        ("A2", "2"),
        ("A3", "3"),
        ("A4", "4"),
        ("C1", "=SUM(A1:A4)"),
        ("C2", "=A3"),
        ("C3", "=SUM($A$2:A3)"),
        ("C4", "=SUM(A:A)"),
    ]);
    let edited = |at, count| {
        let mut s = base.clone();
        s.splice(Splice {
            cols: false,
            at,
            count,
        });
        s
    };
    let s = edited(1, 2);
    assert_eq!(s.input(pos("C1")), "=SUM(A1:A6)");
    assert_eq!(s.input(pos("C4")), "=A5");
    assert_eq!(shown(&s, "C1"), "10");

    let s = edited(2, -1);
    assert_eq!(s.input(pos("C1")), "=SUM(A1:A3)");
    assert_eq!(s.input(pos("C2")), "=#REF!");
    assert_eq!(s.input(pos("C3")), "=SUM(A:A)", "row 4 moved up");
    assert_eq!(shown(&s, "C1"), "7");

    let s = edited(1, -2);
    assert_eq!(s.input(pos("C1")), "=SUM(A1:A2)");
    let mut s = base.clone();
    s.splice(Splice {
        cols: false,
        at: 0,
        count: -2,
    });
    assert_eq!(
        s.input(pos("C1")),
        "=SUM($A$1:A1)",
        "a range losing its first rows starts at the cut"
    );

    let mut s = base;
    s.set_width(2, 200.0);
    s.splice(Splice {
        cols: true,
        at: 0,
        count: 1,
    });
    assert_eq!(s.input(pos("D1")), "=SUM(B1:B4)");
    assert_eq!(s.width(3), 200.0);
}

#[test]
fn sorting_moves_whole_rows_and_leaves_headers_and_totals() {
    let mut s = sheet(&[
        ("A1", "Item"),
        ("B1", "Cost"),
        ("C1", "With tax"),
        ("A2", "Tent"),
        ("B2", "300"),
        ("C2", "=B2*2"),
        ("A3", "Stove"),
        ("B3", "45"),
        ("C3", "=B3*2"),
        ("A4", "Lamp"),
        ("B4", "120"),
        ("C4", "=B4*2"),
        ("A5", "Total"),
        ("B5", "=SUM(B2:B4)"),
    ]);
    s.header = true;
    let region = s.sort_region(pos("B3")).unwrap();
    assert_eq!(region, rect("A2:C4"));
    s.sort(region, 1, false, calc(&s).values());
    let col = |c: &str| {
        (2..=5)
            .map(|r| shown(&s, &format!("{c}{r}")))
            .collect::<Vec<_>>()
    };
    assert_eq!(col("A"), ["Stove", "Lamp", "Tent", "Total"]);
    assert_eq!(col("B"), ["45", "120", "300", "465"]);
    assert_eq!(col("C")[..3], ["90", "240", "600"]);
}

#[test]
fn filling_continues_sequences() {
    let filled = |cells: &[(&str, &str)], src: &str, dst: &str| {
        let mut s = sheet(cells);
        s.fill(rect(src), rect(dst));
        rect(dst)
            .iter()
            .map(|p| calc(&s).display(&s, p))
            .collect::<Vec<_>>()
            .join(" ")
    };
    assert_eq!(filled(&[("A1", "5")], "A1", "A1:A3"), "5 5 5");
    assert_eq!(
        filled(&[("A1", "1"), ("A2", "3")], "A1:A2", "A1:A4"),
        "1 3 5 7"
    );
    assert_eq!(
        filled(&[("A3", "1"), ("A4", "3")], "A3:A4", "A1:A4"),
        "-3 -1 1 3",
        "upward"
    );
    assert_eq!(
        filled(&[("A1", "Week 9")], "A1", "A1:C1"),
        "Week 9 Week 10 Week 11"
    );
    assert_eq!(filled(&[("A1", "Nov")], "A1", "A1:C1"), "Nov Dec Jan");
    assert_eq!(
        filled(&[("A1", "2026-12-31")], "A1", "A1:A2"),
        "Dec 31, 2026 Jan 1, 2027"
    );
    assert_eq!(
        filled(&[("A1", "x"), ("A2", "y")], "A1:A2", "A1:A5"),
        "x y x y x"
    );
    assert_eq!(
        filled(&[("A1", "2"), ("A2", "3"), ("B1", "=A1*10")], "B1", "B1:B2"),
        "20 30"
    );
}

#[test]
fn delimited_text_round_trips() {
    let rows = vec![
        vec!["a".to_string(), "b,\"c\"".into()],
        vec!["line\nbreak".into(), String::new()],
    ];
    assert_eq!(
        delimited::read(&delimited::write(rows.clone(), ','), ','),
        rows
    );
    assert_eq!(
        delimited::read("1\t2\r\n3\t4\r\n", '\t'),
        [["1", "2"], ["3", "4"]]
    );
    assert_eq!(delimited::read("5\" pipe\tx", '\t'), [["5\" pipe", "x"]]);
}

#[test]
fn column_names_round_trip() {
    for (i, name) in [
        (0, "A"),
        (25, "Z"),
        (26, "AA"),
        (51, "AZ"),
        (52, "BA"),
        (701, "ZZ"),
    ] {
        assert_eq!(col_name(i), name);
        assert_eq!(refs::col_index(name), Some(i));
    }
}

/// A data file as the app opens one: positions in three currencies.
fn positions() -> Sheet {
    let rows: &[&[&str]] = &[
        &[
            "booked",
            "name",
            "currency",
            "quantity",
            "price",
            "value_eur",
            "id",
        ],
        &["2026-01-05", "Alpha", "USD", "10", "4.7", "40", "0012"],
        &["2026-02-10", "Beta", "GBP", "2", "100", "240", "0013"],
        &["2026-03-15", "Gamma", "EUR", "1", "50", "50", "0014"],
        &["2026-03-20", "Alpha", "USD", "5", "5", "21", "0015"],
    ];
    let mut s = Sheet::default();
    s.header = true;
    s.file = Some((7, 5));
    let headings: Vec<String> = rows[0].iter().map(|h| h.to_string()).collect();
    s.columns = std::rc::Rc::new(schema::infer(
        &headings,
        4,
        |r, c| rows[r as usize + 1][c as usize],
        false,
        false,
    ));
    for (r, row) in rows.iter().enumerate() {
        for (c, text) in row.iter().enumerate() {
            let cell = Cell {
                input: (*text).into(),
                ..Cell::default()
            };
            s.put(Pos::new(c as u32, r as u32), cell);
        }
    }
    s
}

fn rates() -> World {
    let mut r = fx::Rates::default();
    for (day, usd, gbp) in [
        ((2026, 1, 5), 1.25, 0.8),
        ((2026, 2, 10), 1.2, 0.8),
        ((2026, 3, 13), 1.0, 0.5),
        ((2026, 12, 18), 1.6, 0.4),
    ] {
        let day = date::serial(day.0, day.1, day.2) as i64;
        r.insert(Cur::USD, day, usd);
        r.insert(Cur::new("GBP").unwrap(), day, gbp);
    }
    World::with(r)
}

/// What a formula beside the positions shows.
fn ask(formula: &str) -> String {
    ask_in(positions(), formula)
}

fn ask_in(mut s: Sheet, formula: &str) -> String {
    s.enter(pos("J1"), formula);
    let mut c = Calc::default();
    c.world = rates();
    c.run(&s, now());
    c.display(&s, pos("J1"))
}

fn check_file(cases: &[(&str, &str)]) {
    let wrong: Vec<_> = cases
        .iter()
        .map(|(f, want)| (*f, *want, ask(f)))
        .filter(|(_, want, got)| want != got)
        .collect();
    assert!(wrong.is_empty(), "(formula, expected, got): {wrong:#?}");
}

#[test]
fn amounts_in_different_currencies_never_add_up_by_accident() {
    check_file(&[
        ("=SUM(value_eur)", "€351.00"),
        ("=E2+E5", "$9.70"),
        ("=SUM(price)", "#CUR!"),
        ("=E2+E3", "#CUR!"),
        ("=E2>E3", "#CUR!"),
        ("=E2*D2", "$47.00"),
        ("=E2/E5", "0.94"),
        ("=E3/2", "£50.00"),
        ("=MAX(price)", "#CUR!"),
        ("=SUMIF(currency,\"USD\",price)", "$9.70"),
        ("=SUMIFS(price,currency,\"USD\",quantity,\">5\")", "$4.70"),
        ("=CURRENCY(E3)", "GBP"),
        ("=MONEY(3,\"CHF\")", "CHF 3.00"),
        ("=COUNT(price)", "4"),
        ("=SUM(id)", "0"),
    ]);
}

#[test]
fn conversions_use_the_rate_of_their_own_day() {
    check_file(&[
        // 47/1.25 and 25/1.0: the last rate before 20 March is from the 13th.
        ("=FX(\"USD\",\"EUR\",DATE(2026,1,5))", "0.8"),
        ("=FX(\"USD\",\"EUR\",DATE(2026,3,20))", "1"),
        ("=FX(\"USD\",\"GBP\",DATE(2026,1,5))", "0.64"),
        ("=FX(E2,\"EUR\",A2)", "€3.76"),
        ("=MONEY(E2,\"EUR\")", "#CUR!"),
        ("=SUMIN(\"EUR\",price,booked)", "€183.76"),
        ("=SUMIN(\"EUR\",price*quantity,booked)", "€362.60"),
        ("=FX(\"USD\",\"EUR\",DATE(2025,1,1))", "#RATE!"),
        ("=FX(\"USD\",\"EUR\",DATE(2026,8,1))", "#RATE!"),
        ("=SUMIN(\"EUR\",quantity,booked)", "#CUR!"),
    ]);
}

#[test]
fn formulas_read_columns_by_name() {
    let mut s = positions();
    s.enter(pos("H1"), "total");
    s.enter(pos("H2"), "=[@quantity]*[@price]");
    s.fill(rect("H2"), rect("H2:H5"));
    assert_eq!(shown(&s, "H3"), "£200.00");
    assert_eq!(shown(&s, "H5"), "$25.00");
    s.enter(pos("F6"), "=SUM(value_eur)");
    assert_eq!(
        shown(&s, "F6"),
        "€351.00",
        "a total isn't part of its own column"
    );
    assert_eq!(s.data(), (7, 5));
    assert_eq!(ask("=SUM([nope])"), "#NAME?");
    assert_eq!(ask("=SUM(Quantity)"), "18", "case doesn't matter");
}

#[test]
fn a_formula_can_fill_several_cells() {
    let mut s = positions();
    s.enter(pos("J1"), "=FILTER(name,quantity>=5)");
    assert_eq!(
        (shown(&s, "J1").as_str(), shown(&s, "J2").as_str()),
        ("Alpha", "Alpha")
    );
    s.enter(pos("K1"), "=UNIQUE(name)");
    assert_eq!(shown(&s, "K3"), "Gamma");
    s.enter(pos("L1"), "=COUNTA(K1:K9)");
    assert_eq!(shown(&s, "L1"), "3", "reads what the others filled");
    s.enter(pos("K2"), "mine");
    assert_eq!(shown(&s, "K1"), "#SPILL!");
    assert_eq!(shown(&s, "K2"), "mine", "never writes over what was typed");
    s.enter(pos("K2"), "");
    s.enter(pos("M1"), "=GROUPBY(currency,quantity,\"SUM\")");
    let c = calc(&s);
    let at = |p: &str| c.display(&s, pos(p));
    let got: Vec<String> = ["M1", "N1", "M2", "N2", "M3", "N3"]
        .iter()
        .map(|p| at(p))
        .collect();
    assert_eq!(got, ["EUR", "1", "GBP", "2", "USD", "15"]);
    s.enter(pos("P1"), "=SORT(FILTER(A2:E5,currency=\"USD\"),5,-1)");
    let c = calc(&s);
    assert_eq!(c.display(&s, pos("P1")), "Mar 20, 2026");
    assert_eq!(c.display(&s, pos("T1")), "$5.00");
    assert_eq!(c.spilled_from(pos("T2")), Some(pos("P1")));
}

#[test]
fn the_added_functions_match_known_results() {
    check_file(&[
        ("=LET(a,2,b,a*3,a+b)", "8"),
        ("=IRR(VSTACK(-100,60,60))*1", "0.1306623863"),
        (
            "=ROUND(XIRR(VSTACK(-1000,1100),VSTACK(DATE(2025,1,1),DATE(2026,1,1))),6)",
            "10%",
        ),
        ("=PERCENTILE(SEQUENCE(5),0.25)", "2"),
        ("=QUARTILE(SEQUENCE(4),3)", "3.25"),
        ("=QUARTER(DATE(2026,8,1))", "3"),
        ("=ISOWEEKNUM(DATE(2027,1,1))", "53"),
        ("=SUM(SEQUENCE(4)*2)", "20"),
        ("=TEXTSPLIT(\"a-b\",\"-\")", "a"),
        ("=TEXTBEFORE(\"a-b\",\"-\")&TEXTAFTER(\"a-b\",\"-\")", "ab"),
        ("=TEXTAFTER(\"/a/b/c\",\"/\",-1)", "c"),
        ("=TEXTBEFORE(\"/a/b/c\",\"/\",3)", "/a/b"),
        ("=DATEDIF(DATE(2025,1,31),DATE(2026,3,1),\"M\")", "13"),
        ("=WORKDAY(DATE(2026,12,18),1)", "Dec 21, 2026"),
        ("=COUNTUNIQUE(name)", "3"),
        ("=TEXT(1234.5,\"#.##0,00\")", "1.234,50"),
        ("=SUM(IF(currency=\"USD\",quantity,0))", "15"),
        ("=SUMPRODUCT((currency=\"USD\")*quantity)", "15"),
    ]);
}

#[test]
fn filters_hide_rows_and_subtotals_leave_them_out() {
    let mut s = positions();
    s.set_filter(2, Some(filter::Filter::parse("USD")));
    s.enter(pos("J1"), "=SUBTOTAL(9,quantity)");
    let c = calc(&s);
    assert_eq!(c.hidden().iter().collect::<Vec<_>>(), [2, 3]);
    assert_eq!(c.display(&s, pos("J1")), "15");
    let sums = c.summary(rect("E2:E5")).sums;
    assert_eq!(sums, [(Some(Cur::USD), 9.7)]);
}

#[test]
fn typing_in_a_file_writes_what_the_file_would() {
    let mut s = positions();
    s.enter(pos("E2"), "£5.25");
    assert_eq!((s.input(pos("E2")), s.input(pos("C2"))), ("5.25", "GBP"));
    s.enter(pos("F2"), "€1,200.50");
    assert_eq!(s.input(pos("F2")), "1200.50");
    s.enter(pos("G2"), "0007");
    assert_eq!(s.input(pos("G2")), "0007");
    s.enter(pos("A2"), "2026-04-01");
    assert_eq!(s.input(pos("A2")), "2026-04-01");
    assert_eq!(shown(&s, "A2"), "Apr 1, 2026");
    assert_eq!(shown(&s, "G2"), "0007");
}

#[test]
fn columns_follow_insertions() {
    let mut s = positions();
    s.set_filter(2, Some(filter::Filter::parse("USD")));
    s.freeze = 2;
    s.splice(Splice {
        cols: true,
        at: 1,
        count: 1,
    });
    assert_eq!(s.file, Some((8, 5)));
    assert_eq!(s.columns[&5].money, schema::Money::From(3));
    assert_eq!(s.filters.keys().copied().collect::<Vec<_>>(), [3]);
    assert_eq!(s.freeze, 3);
    s.splice(Splice {
        cols: true,
        at: 3,
        count: -1,
    });
    assert_eq!(s.columns[&4].money, schema::Money::None);
}
