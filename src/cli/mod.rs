//! The command line: everything the app does to a table, without its window.
//!
//! Commands read and write files themselves. A window that has the file open notices and shows
//! the change. Results go to standard output, and what went wrong to standard error with a
//! status of 2. `check` and `calc` end with 1 when they find a problem in the table.

mod args;
mod check;
mod diff;
mod dress;
mod edit;
mod export;
mod folder;
mod history;
mod look;
mod money;
mod pdf;
mod render;
mod setup;
pub mod source;
mod text;
mod xlsx;

use args::{Args, Command, Flag, flag};

/// A command's status, or what stopped it.
pub type Done = Result<u8, String>;

const WHERE: Flag = flag(
    "where",
    "TEST",
    "Only rows that pass, such as currency=USD, amount>=100, name~coffee, status!=paid or currency=EUR|USD. Repeat to require several (-w)",
);
const COLS: Flag = flag("cols", "NAMES", "Only these columns, separated by commas");
const JSON: Flag = flag("json", "", "Write JSON, with exact values");
const IN: Flag = flag("in", "CUR", "Also convert amounts to this currency");
const DATE: Flag = flag(
    "date",
    "COLUMN|DAY",
    "Which date sets the exchange rate: a column, a day, or today. Default: the table's date column",
);
const COLOR: Flag = flag(
    "color",
    "COLOUR",
    "gray, red, orange, yellow, green, teal, blue, purple, pink, accent or none",
);
const DRY: Flag = flag("dry-run", "", "Show what would change without writing it");
const ALL: Flag = flag("all", "", "Allow a change to more than one row");

pub const COMMANDS: &[Command] = &[
    Command {
        name: "show",
        takes: "FILE [RANGE]",
        about: "Print a table",
        flags: &[
            &COLS,
            &WHERE,
            &flag(
                "sort",
                "COLUMN",
                "Order by a column, or -COLUMN for largest first",
            ),
            &IN,
            &DATE,
            &flag(
                "limit",
                "N",
                "How many rows to print, 0 for all. Default: 40 (-n)",
            ),
            &flag("tail", "", "The last rows instead of the first"),
            &flag("formulas", "", "Formulas instead of their results"),
            &flag("raw", "", "Values as the file has them, without styles"),
            &flag("wide", "", "Don't cut long text short"),
            &JSON,
            &flag("csv", "", "Write CSV"),
            &flag("md", "", "Write a Markdown table"),
        ],
        examples: &[
            "tables show prices.csv --where currency=USD --sort -amount",
            "tables show payments.csv --cols booking_date,amount --in EUR",
            "tables show prices.csv B2:D9 --json",
        ],
        run: look::show,
    },
    Command {
        name: "columns",
        takes: "FILE",
        about: "List a table's columns: their type, currency and an example",
        flags: &[&JSON],
        examples: &["tables columns prices.csv"],
        run: look::columns,
    },
    Command {
        name: "sum",
        takes: "FILE COLUMN…",
        about: "Total columns, each currency on its own",
        flags: &[
            &flag(
                "by",
                "COLUMN",
                "A total for each value of a column. Repeat for more",
            ),
            &WHERE,
            &IN,
            &DATE,
            &JSON,
        ],
        examples: &[
            "tables sum payments.csv amount --by currency",
            "tables sum payments.csv amount --in EUR --date booking_date",
        ],
        run: look::sum,
    },
    Command {
        name: "calc",
        takes: "[FILE] FORMULA…",
        about: "Work out formulas, with a table's columns by name",
        flags: &[&JSON],
        examples: &[
            "tables calc prices.csv '=SUM(quantity)' '=MAX(B:B)'",
            "tables calc payments.csv '=SUMIN(\"EUR\", amount, booking_date)'",
            "tables calc '=PMT(4%/12, 360, 250000)'",
        ],
        run: look::calc,
    },
    Command {
        name: "set",
        takes: "FILE CELL=VALUE… | COLUMN=VALUE… --where TEST",
        about: "Change cells. A value that starts with = is a formula",
        flags: &[&WHERE, &ALL, &DRY, &JSON],
        examples: &[
            "tables set prices.csv price=4.85 --where name=Alpha",
            "tables set prices.csv C7=12 D7=\"2026-12-21\"",
            "tables set prices.csv status=closed --where quantity=0 --all --dry-run",
        ],
        run: edit::set,
    },
    Command {
        name: "add",
        takes: "FILE COLUMN=VALUE…",
        about: "Add a row under the data",
        flags: &[
            &flag(
                "from",
                "CSV",
                "Add every row of a file with the same headings, or - for standard input",
            ),
            &DRY,
            &JSON,
        ],
        examples: &["tables add prices.csv name=Delta currency=EUR price=12.5"],
        run: edit::add,
    },
    Command {
        name: "delete",
        takes: "FILE [ROW…]",
        about: "Delete rows, by number or by --where",
        flags: &[&WHERE, &ALL, &DRY, &JSON],
        examples: &["tables delete prices.csv --where quantity=0 --all"],
        run: edit::delete,
    },
    Command {
        name: "sort",
        takes: "FILE COLUMN",
        about: "Put the rows of a file in order",
        flags: &[&flag("desc", "", "Largest first"), &DRY, &JSON],
        examples: &["tables sort prices.csv price --desc"],
        run: edit::sort,
    },
    Command {
        name: "column",
        takes: "FILE COLUMN",
        about: "Add a worked out column, or change how one looks",
        flags: &[
            &flag(
                "formula",
                "FORMULA",
                "Works out every row, such as =[@quantity]*[@price]",
            ),
            &flag(
                "format",
                "TYPE",
                "auto, text, number, currency, percent, date or datetime",
            ),
            &flag(
                "currency",
                "CUR|COLUMN",
                "The currency its amounts are in, or the column that says",
            ),
            &flag("decimals", "N", "How many decimals to show"),
            &flag("width", "N", "Its width, or auto"),
            &flag(
                "filter",
                "TEST",
                "Show only rows that pass in the app, or none",
            ),
            &flag(
                "title",
                "TEXT",
                "What its heading says instead of its name, or none",
            ),
            &flag(
                "show",
                "HOW",
                "bars behind numbers, heat, signs for red and green, badges for words, links to other files, or none",
            ),
            &COLOR,
            &flag(
                "badges",
                "TEXT=COLOUR,…",
                "The colours of words, such as paid=green,open=yellow",
            ),
            &flag("wrap", "", "Long text goes on under itself"),
            &flag("no-wrap", "", "Long text stays on one line"),
            &flag(
                "choices",
                "A,B,…",
                "What there is to pick from, or none to take anything",
            ),
            &flag("hide", "", "Leave it out of the app and pictures"),
            &flag("unhide", "", "Show it again"),
            &flag("remove", "", "Take it out, with its data"),
            &DRY,
            &JSON,
        ],
        examples: &[
            "tables column prices.csv value --formula '=[@quantity]*[@price]'",
            "tables column prices.csv note --hide",
            "tables column prices.csv status --title Status --badges open=yellow,paid=green",
            "tables column prices.csv status --choices open,paid,late",
        ],
        run: edit::column,
    },
    Command {
        name: "look",
        takes: "FILE",
        about: "Dress a whole table: a title, coloured headings, stripes",
        flags: &[
            &flag("title", "TEXT", "A title above the cells, or none"),
            &flag("note", "TEXT", "A line under the title, or none"),
            &flag(
                "accent",
                "COLOUR",
                "Colour the headings, stripes and bars. accent follows the desktop's theme",
            ),
            &flag("stripes", "on|off", "Every other row on a band"),
            &flag("lines", "on|off", "Lines between cells"),
            &flag("freeze", "N", "How many columns stay in view"),
            &DRY,
        ],
        examples: &[
            "tables look invoices.csv --title Invoices --accent blue --stripes on --lines off",
        ],
        run: dress::look,
    },
    Command {
        name: "card",
        takes: "FILE LABEL [FORMULA]",
        about: "Put a figure on a card above the cells, or change it",
        flags: &[
            &flag("note", "TEXT", "A smaller line under it: text or a formula"),
            &COLOR,
            &flag("decimals", "N", "How many decimals to show"),
            &flag("percent", "", "Show it as a percentage"),
            &flag(
                "signs",
                "value|FORMULA",
                "Red below zero and green above, by its own value or a formula's, or none",
            ),
            &flag("link", "FILE", "The file a press on it opens, or none"),
            &flag("remove", "", "Take the card away"),
            &DRY,
        ],
        examples: &[
            "tables card invoices.csv Total '=SUMIN(\"EUR\",amount,issued)' --color green",
            "tables card invoices.csv Open '=COUNTIFS(status,\"open\")' --note 'to chase'",
        ],
        run: dress::card,
    },
    Command {
        name: "rule",
        takes: "FILE --on COLUMN|RANGE --when TEST",
        about: "Colours that follow what cells hold. Without options, lists a table's rules",
        flags: &[
            &flag("on", "COLUMN|RANGE", "Which cells it is about"),
            &flag(
                "when",
                "TEST",
                "'< 0', '= late', or a formula as for the first cell, such as '=[@due]<TODAY()'",
            ),
            &flag("row", "", "Colour the whole row"),
            &flag("color", "COLOUR", "The colour of the text"),
            &flag("fill", "COLOUR", "The colour behind it"),
            &flag("solid", "", "The fill at full strength"),
            &flag("bold", "", "Bold text"),
            &flag("remove", "N", "Take rule number N away"),
            &flag("clear", "", "Take every rule away"),
            &DRY,
        ],
        examples: &[
            "tables rule invoices.csv --on status --when '= late' --fill red --row",
            "tables rule stock.csv --on B+2:D+2 --when '< 0' --color red",
            "tables rule stock.csv",
        ],
        run: dress::rule,
    },
    Command {
        name: "chart",
        takes: "FILE TITLE",
        about: "Draw a chart above the cells, or change it",
        flags: &[
            &flag(
                "kind",
                "KIND",
                "bars, columns, line, donut or scatter. Default: bars",
            ),
            &flag(
                "labels",
                "COLUMN",
                "What the parts are called: a column, or a formula that gives a list",
            ),
            &flag(
                "values",
                "COLUMN",
                "What it draws: a column or a formula. Repeat it to compare several. A scatter takes two: across and up",
            ),
            &flag("names", "A,B", "What each of several values is called"),
            &flag("colors", "COLOURS", "Their colours, in order"),
            &flag("remove", "", "Take the chart away"),
            &DRY,
        ],
        examples: &[
            "tables chart budget.csv 'In and out' --kind columns --labels month --values in --values out --colors green,red",
            "tables chart stock.csv Value --kind donut --labels name --values '=price*quantity'",
        ],
        run: dress::chart,
    },
    Command {
        name: "style",
        takes: "FILE RANGE…",
        about: "Dress cells: bold, colours, size, lines. B+2 is the second row under the data",
        flags: &[
            &flag("bold", "", "Bold text"),
            &flag("no-bold", "", "Text that isn't bold"),
            &flag("italic", "", "Slanted text"),
            &flag("size", "N", "The size of the text. Usual is 13"),
            &flag("color", "COLOUR", "The colour of the text"),
            &flag("fill", "COLOUR", "The colour behind it"),
            &flag("solid", "", "The fill at full strength"),
            &flag("line", "WHERE", "A line above, below, both or box"),
            &flag("align", "SIDE", "left, center or right"),
            &flag(
                "format",
                "KIND",
                "auto, text, number, percent, date or datetime",
            ),
            &flag("decimals", "N", "How many decimals to show"),
            &flag("clear", "", "Start from nothing"),
            &DRY,
        ],
        examples: &[
            "tables style invoices.csv A+2:F+2 --bold --line above",
            "tables style invoices.csv B7 --fill yellow",
        ],
        run: dress::style,
    },
    Command {
        name: "folder",
        takes: "[add NAME FILE… | remove NAME [FILE…] | rename OLD NEW]",
        about: "Groups of files in the app's list. Files stay where they are on disk",
        flags: &[&JSON],
        examples: &[
            "tables folder",
            "tables folder add Studio rent.csv market.csv",
            "tables folder remove Studio rent.csv",
            "tables folder rename Studio 'Verdana studio'",
        ],
        run: folder::run,
    },
    Command {
        name: "snapshot",
        takes: "FILE…",
        about: "Note today's figures from a table's cards in NAME.history.csv, for a chart over time",
        flags: &[
            &flag("date", "DAY", "The day they are of. Default: today"),
            &DRY,
            &JSON,
        ],
        examples: &[
            "tables snapshot net-worth.csv",
            "tables chart net-worth.csv 'Over time' --kind line --labels \"='net-worth.history.csv'!date\" --values \"='net-worth.history.csv'![Net worth]\"",
        ],
        run: history::snapshot,
    },
    Command {
        name: "new",
        takes: "FILE COLUMN…",
        about: "Make a CSV file with these headings",
        flags: &[],
        examples: &["tables new trips.csv date place cost_eur"],
        run: edit::new,
    },
    Command {
        name: "check",
        takes: "FILE|FOLDER…",
        about: "Look for mistakes: errors, mixed currencies, missing rates, odd values",
        flags: &[
            &flag(
                "tolerance",
                "PERCENT",
                "How far a converted column may be from the rate. Default: 2",
            ),
            &flag("strict", "", "End with status 1 for warnings too"),
            &flag(
                "each",
                "N",
                "How many of the same problem to list. Default: 5",
            ),
            &JSON,
        ],
        examples: &["tables check prices.csv", "tables check finance/ --strict"],
        run: check::run,
    },
    Command {
        name: "diff",
        takes: "FILE [REVISION|FILE]",
        about: "What changed since the last commit, a revision or another file, cell by cell",
        flags: &[&JSON],
        examples: &[
            "tables diff prices.csv",
            "tables diff prices.csv main~3",
            "tables diff old.csv new.csv",
        ],
        run: diff::run,
    },
    Command {
        name: "render",
        takes: "FILE [RANGE]",
        about: "Draw a table as a PNG, to check it by eye",
        flags: &[
            &flag(
                "out",
                "PNG",
                "Where to write it. Default: a temporary file, whose name is printed (-o)",
            ),
            &COLS,
            &WHERE,
            &flag("limit", "N", "How many rows to draw. Default: 50 (-n)"),
            &flag("changes", "", "Mark what changed since the last commit"),
            &flag("since", "REVISION", "Mark what changed since a revision"),
            &flag(
                "theme",
                "NAME",
                "light, dark, desktop or an Omarchy theme's folder. Default: desktop",
            ),
            &flag("scale", "N", "Pixels per point. Default: 2"),
            &flag("all", "", "Hidden columns and filtered rows too"),
        ],
        examples: &[
            "tables render prices.csv -o prices.png",
            "tables render prices.csv --changes --cols name,price",
        ],
        run: render::run,
    },
    Command {
        name: "export",
        takes: "FILE",
        about: "Write a table for others: an Excel workbook, or a PDF on A4 or CSV of what is in view",
        flags: &[
            &flag(
                "out",
                "FILE",
                "Where to write it. Its ending says what it is: .xlsx, .pdf or .csv (-o)",
            ),
            &COLS,
            &WHERE,
            &flag("all", "", "Hidden columns and filtered rows too"),
        ],
        examples: &[
            "tables export invoices.csv -o invoices.xlsx",
            "tables export invoices.csv -o open.pdf --where status=open",
        ],
        run: export::run,
    },
    Command {
        name: "open",
        takes: "FILE",
        about: "Open a file in the app",
        flags: &[],
        examples: &["tables open prices.csv"],
        run: setup::open,
    },
    Command {
        name: "list",
        takes: "",
        about: "List the app's own tables. Name one as @Title in place of a file",
        flags: &[&JSON],
        examples: &["tables show '@Monthly Budget'"],
        run: setup::list,
    },
    Command {
        name: "fx",
        takes: "[update | [AMOUNT] FROM TO [DAY]]",
        about: "Exchange rates: which there are, a conversion, or a download of the ECB's",
        flags: &[&JSON],
        examples: &[
            "tables fx",
            "tables fx update",
            "tables fx 250 USD EUR 2026-03-31",
        ],
        run: money::fx,
    },
    Command {
        name: "config",
        takes: "[SETTING VALUE]",
        about: "How numbers and dates look: numbers, dates, clock and currency",
        flags: &[&flag("unset", "", "Go back to the system's own")],
        examples: &[
            "tables config",
            "tables config numbers 1.234,56",
            "tables config currency EUR",
            "tables config dates --unset",
        ],
        run: setup::config,
    },
    Command {
        name: "functions",
        takes: "[WORD]",
        about: "List the functions formulas can use",
        flags: &[&JSON],
        examples: &["tables functions date"],
        run: setup::functions,
    },
    Command {
        name: "skill",
        takes: "",
        about: "Print instructions for coding agents, or install them",
        flags: &[&flag(
            "install",
            "",
            "Put them where Claude Code and Codex look for skills",
        )],
        examples: &["tables skill --install"],
        run: setup::skill,
    },
];

/// Whether the program was asked for something other than its window.
pub fn wants(args: &[String]) -> bool {
    let Some(first) = args.first() else {
        return false;
    };
    ["help", "--help", "-h", "version", "--version", "-V"].contains(&first.as_str())
        || COMMANDS.iter().any(|c| c.name == first)
        // A mistyped command shouldn't open a window. Files and the toolkit's own options may.
        || (!first.starts_with("--") && !std::path::Path::new(first).exists() && !crate::files::is_table(first.as_ref()))
}

pub fn run(args: &[String]) -> u8 {
    match start(args) {
        Ok(status) => status,
        Err(e) => {
            eprintln!("tables: {e}");
            2
        }
    }
}

fn start(args: &[String]) -> Done {
    let first = args[0].as_str();
    match first {
        "help" | "--help" | "-h" => {
            text::out(&match args.get(1) {
                Some(name) => help(find(name)?),
                None => overview(),
            });
            return Ok(0);
        }
        "version" | "--version" | "-V" => {
            text::out(concat!("tables ", env!("CARGO_PKG_VERSION"), "\n"));
            return Ok(0);
        }
        _ => {}
    }
    let command = find(first)?;
    if args[1..]
        .iter()
        .take_while(|a| *a != "--")
        .any(|a| a == "--help" || a == "-h")
    {
        text::out(&help(command));
        return Ok(0);
    }
    (command.run)(&Args::read(command, &args[1..])?)
}

fn find(name: &str) -> Result<&'static Command, String> {
    COMMANDS
        .iter()
        .find(|c| c.name == name)
        .ok_or_else(|| format!("There is no command {name:?}. `tables help` lists them."))
}

fn overview() -> String {
    let mut out = String::from(
        "Tables: a small, quick spreadsheet.\n\n\
         tables                   Open the app\n\
         tables FILE              Open a CSV file in it\n\n",
    );
    for c in COMMANDS {
        out.push_str(&format!("tables {:<17} {}\n", c.name, c.about));
    }
    out.push_str(
        "tables mcp               Serve the app's tables to an agent over MCP\n\n\
         `tables help COMMAND` says more. FILE is a CSV or TSV file, or @Title for one of the app's own tables.\n",
    );
    out
}

fn help(c: &Command) -> String {
    let mut out = format!("{}.\n\ntables {} {}\n", c.about, c.name, c.takes);
    if !c.flags.is_empty() {
        out.push('\n');
        let names: Vec<String> = c
            .flags
            .iter()
            .map(|f| format!("--{} {}", f.name, f.value).trim_end().to_string())
            .collect();
        let width = names.iter().map(String::len).max().unwrap_or(0);
        for (f, name) in c.flags.iter().zip(names) {
            out.push_str(&format!("  {name:<width$}  {}\n", f.about));
        }
    }
    out.push_str("\nExamples:\n");
    for e in c.examples {
        out.push_str(&format!("  {e}\n"));
    }
    out
}

/// The first word, which every command on a table needs.
fn table_word(a: &Args) -> Result<&str, String> {
    a.words
        .first()
        .map(String::as_str)
        .ok_or_else(|| "Which file? Give a CSV file, or @Title for one of the app's tables.".into())
}

#[cfg(test)]
mod tests;
