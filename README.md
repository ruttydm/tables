<div align="center">

<img src="assets/icon.png" width="96" alt="">

# Tables

**A small, quick, native spreadsheet for your CSV files.**<br>
One app for the desktop, one command for the terminal, and every currency kept straight.

[Install](#install) · [The app](#the-app) · [Currencies](#currencies) · [Command line](#command-line) · [Agents](#agents) · [Formulas](#formulas) · [Settings](#settings)

<img src="assets/screenshot-invoices.png" width="920" alt="Tables with a CSV file of invoices in five currencies. The amounts are selected, and the corner shows a sum for each currency and what they come to in euros.">

</div>

This is a fork of [Tables](https://github.com/taylorotwell/tables) by Taylor Otwell, a spreadsheet with the calm of a notes app, written in Rust with [Rune](https://github.com/anomalyco/rune). The fork adds:

- **Your files, in place.** Open a CSV, change a cell, and only that cell changes in the file. Separators, quotes, line endings and number style stay as they were, so `git diff` stays small.
- **Several currencies at once.** Each amount knows its currency. Dollars and euros never add up to a wrong number, and conversions use the rate of each row's own date.
- **A full command line.** Show, query, edit, check, compare and draw tables without opening the app.
- **A home on Linux.** On [Omarchy](https://omarchy.org) it wears your desktop's theme, and changes along with it.

## Install

You need [Rust](https://rustup.rs) and a Linux desktop. On Omarchy, `omarchy install dev-env rust` sets up Rust.

```bash
git clone https://github.com/ruttydm/tables
cd tables
scripts/omarchy.sh
```

The script works on any Linux desktop. It builds Tables, puts it in `~/.local/bin`, adds it to your launcher, and lists it under "Open with" for CSV files. Run it again after `git pull` to update, or with `--remove` to uninstall. Your tables are kept.

Then, if you use more than one currency:

```bash
tables fx update
```

<details>
<summary>On a Mac</summary>

The [Mac download](https://github.com/taylorotwell/tables/releases/latest) is the original app, without what this fork adds. `scripts/mac-app.sh` builds the app from this source, but the additions haven't been tried on a Mac yet.

</details>

## The app

```bash
tables                  # your own tables
tables invoices.csv     # a file
```

- **Files and tables side by side.** The sidebar lists the files you opened next to the tables you keep in the app.
- **Folders for what goes together.** Drag files into a folder and fold it away. They stay where they are on disk.
- **It follows the file.** When a script, an editor or an agent changes the file, the window shows it straight away.
- **Columns that make sense by themselves.** Tables recognises dates, amounts and currencies, fits each column to what's in it, and keeps the headings in view.
- **Freeze, hide, filter, sort and find.** Right-click a heading for a column's options, and press <kbd>Ctrl</kbd> <kbd>F</kbd> to find.
- **Lists to pick from.** A status column can offer its own words: press <kbd>Alt</kbd> <kbd>↓</kbd> or the arrow in the cell.
- **Straight to the source.** When a cell or card reads another file, <kbd>Ctrl</kbd> <kbd>Enter</kbd> or a click opens it.
- **Totals as you select**, one for each currency and one for all of them together.
- **Undo for everything**, including what an agent did.

<img src="assets/folders.png" width="920" alt="Tables with two folders in the sidebar. The open file, Vans for sale, has cards, a chart of price against distance, wrapped notes, and a list open to pick a verdict from.">

<kbd>Ctrl</kbd> <kbd>PgUp</kbd> and <kbd>Ctrl</kbd> <kbd>PgDn</kbd> go to the previous and next table. Folders of a project are kept in its `.tables.toml`, so they come along with Git. You can make them from the terminal too:

```bash
tables folder add 'New van' vans.csv trips.csv
```

### It wears your theme

On Omarchy, Tables takes its colours, font and corners from the desktop. Switch themes, and the open window follows.

| | |
| --- | --- |
| <img src="assets/theme-gruvbox.png" alt="Tables in the Gruvbox theme"> | <img src="assets/theme-catppuccin-latte.png" alt="Tables in the Catppuccin Latte theme"> |
| <img src="assets/theme-everforest.png" alt="Tables in the Everforest theme"> | <img src="assets/theme-rose-pine.png" alt="Tables in the Rosé Pine theme"> |

Elsewhere it has a light and a dark look of its own, and follows your system.

## Currencies

An amount gets its currency from a `currency` column beside it, from its heading (`cost_eur`), or from how you typed it (`€5`, `12 USD`). Mixing them is an error instead of a number that looks right:

```console
$ tables calc invoices.csv '=SUM(amount)'
#CUR!
=SUM(amount): This mixes currencies. Convert them with SUMIN or FX.
```

Say what you want them in, and each row is converted at the last rate on or before its date. You always see which rates were used:

```console
$ tables sum invoices.csv amount --by client --in EUR
client           count             sum       in EUR
───────────────  ─────  ──────────────  ───────────
Alpenblick AG        3   CHF 19,450.75   €20,868.58
Fjord Audio          2  NOK 103,700.00    €9,628.75
Harbour & Finch      5      £15,752.50   €18,453.83
Kestrel Labs         3      $27,600.25   €24,403.13
Maison Verte         3       €6,830.50    €6,830.50
Nordlys Studio       4       €8,575.00    €8,575.00
Tidewater Co-op      2      $15,000.00   €13,396.62
Total                                   €102,156.41
Converted to EUR with the last rate on or before each row’s issued:
  1 CHF = 1.05921–1.08696 EUR, 3 amounts, rates of 2026-07-02 to 2026-12-08
  1 GBP = 1.15868–1.19755 EUR, 5 amounts, rates of 2026-06-12 to 2026-11-27
  1 NOK = 0.0910167–0.0941265 EUR, 2 amounts, rates of 2026-07-21 to 2026-10-16
  1 USD = 0.860956–0.909918 EUR, 5 amounts, rates of 2026-06-25 to 2026-11-20
```

`tables fx update` downloads the European Central Bank's daily rates, which go back to 1999. Tables never goes online for rates by itself. A project can also bring [its own rates](#settings), and those come first. When there is no rate for an amount, Tables says so and doesn't guess.

## Command line

Everything works on the file itself. No window has to be open.

| | |
| --- | --- |
| `tables show` | Print a table, or the part you ask for |
| `tables columns` | List the columns with their types and currencies |
| `tables sum` | Add up columns, by group and in one currency |
| `tables calc` | Work out a formula with the columns by name |
| `tables set`, `add`, `delete`, `sort` | Change the data |
| `tables column` | Add a worked out column, or change how one looks |
| `tables look`, `card`, `chart`, `rule`, `style` | [Dress a table](#looks) |
| `tables folder` | Group files in the app's sidebar |
| `tables snapshot` | Keep today's figures, [for a chart over time](#over-time) |
| `tables export` | [Write Excel, PDF or CSV](#for-others) |
| `tables check` | Look for mistakes in a file or a whole folder |
| `tables diff` | See what changed, cell by cell |
| `tables render` | Draw a table as a picture |
| `tables fx` | Look up, convert with, or download exchange rates |

`tables help` lists the rest, and `tables help show` explains one command with examples.

**Ask for what you need.**

```console
$ tables show invoices.csv --where status=sent --cols invoice,client,amount,in_eur
row  invoice   client                  amount     in_eur
───  ────────  ───────────────  ─────────────  ─────────
 16  2026-095  Fjord Audio      NOK 61,200.00  €5,760.54
 18  2026-097  Maison Verte         €1,640.50  €1,640.50
 19  2026-098  Tidewater Co-op      $9,850.00  €8,962.69
 21  2026-100  Alpenblick AG     CHF 6,250.00  €6,736.37
 22  2026-101  Nordlys Studio       €1,250.00  €1,250.00
 23  2026-102  Maison Verte         €2,210.00  €2,210.00
6 matching rows
```

Add `--json`, `--csv` or `--md` to pass it on.

**Change it, and see everything that changed with it.**

```console
$ tables set invoices.csv amount=9850 --where invoice=2026-098
F19 amount (2026-098): 9300.00 → 9850.00
H19 in_eur (2026-098): €8,462.24 → €8,962.69
H24 in_eur (Total): €99,445.96 → €99,946.41
Changed 3 cells.
```

A change to more than one row needs `--all`, and `--dry-run` shows it without writing it.

**Catch mistakes.**

```console
$ tables check invoices.csv
invoices.csv
  warning  F3 amount: "3.150,5x" isn’t a number, unlike the rest of the column.
  warning  D10 issued: "2026-08-91" isn’t a date, unlike the rest of the column.
1 file: 0 errors, 2 warnings.
```

It also finds formula errors, in cells, cards and charts, missing rates, and converted columns that don't match the rate. It ends with status 1 when there are errors, so it fits in a commit hook or CI. `--strict` counts warnings too.

**Look at it.** `render` draws the table the way the app does, with the changes since your last commit marked:

```bash
tables render invoices.csv A14:I24 --changes --theme light -o changes.png
```

<img src="assets/render-changes.png" width="760" alt="A picture of the invoices, with two changed cells and one added row marked in yellow">

## Looks

A table can have a title, figures on cards and charts above its cells, and coloured headings, stripes, badges and bars in them.

<img src="assets/look.png" width="900" alt="Invoices with a title, four figures on cards, a bar chart and a donut above a table with coloured headings, badges and bars">

The window's toolbar stays as it is. You dress a table from the command line, or ask your agent to:

```bash
tables look invoices.csv --title Invoices --accent accent --stripes on --lines off
tables card invoices.csv 'Still open' '=SUMIFS(in_eur,status,"sent")' --color orange
tables chart invoices.csv 'By status' --kind donut --labels '=UNIQUE(status)' --values '=SUMIFS(in_eur,status,UNIQUE(status))'
tables column invoices.csv status --title Status --badges paid=green,sent=blue
tables column invoices.csv in_eur --title 'In euros' --show bars
tables rule invoices.csv --on status --when '= late' --row --fill red
tables style invoices.csv A+2:H+2 --bold --fill accent --line above
```

| | |
| --- | --- |
| Charts | `bars`, `columns`, `line`, `donut`, `scatter`. Point at one for its exact numbers |
| In a column (`--show`) | `bars`, `heat`, `signs` (green and red numbers), `badges`, `links` (names of files to open) |
| Also in a column | `--wrap` for long text, `--choices open,paid,late` for a list to pick from |
| Colours by value | `tables rule` for cells and rows, `--signs` for a card |
| Colours | `gray`, `red`, `orange`, `yellow`, `green`, `teal`, `blue`, `purple`, `pink`, and `accent` for your theme's own |

Cards and charts take formulas, so they follow the data. `B+2` is the second row under the data, and `{B+2}` is that cell in a formula: both stay right when rows are added. Colours come from your theme, light or dark, and a fill also comes in `pale`, `medium` and `deep`, such as `"deep blue"`.

It is all kept in the `.view.toml` file described under [Formulas](#formulas), and the CSV stays as it was.

### Over time

A table says how things are now. `snapshot` writes the figures on its cards to a file beside it, one row for each day, and a chart can read them from there:

```bash
tables snapshot money.csv
tables chart money.csv 'Over time' --kind line --labels "='money.history.csv'!date" --values "='money.history.csv'![Net worth]"
```

It only does so when you run it. Put it in a timer, or in a script that updates the table.

### For others

```bash
tables export invoices.csv -o invoices.xlsx
tables export invoices.csv -o open.pdf --where status=sent
```

The workbook has real numbers, dates and currencies, the colours, and the cards and charts on a sheet of their own. Formulas that Excel knows stay formulas, and the others go in as their results. The PDF is on A4, with the headings on every page. In the app, both are under **Export** in the <kbd>⋯</kbd> menu.

## Agents

Coding agents do well with the command line, and can check their own work with `render`. One command teaches Claude Code and Codex how to use it:

```bash
tables skill --install
```

For agents without a terminal, Tables is also an [MCP](https://modelcontextprotocol.io) server. It works on the tables in the open app while you watch:

```bash
claude mcp add --scope user tables -- ~/.local/bin/tables mcp
codex mcp add tables -- ~/.local/bin/tables mcp
```

You can undo an agent's edits one step at a time, and agents can't delete a whole table over MCP.

## Formulas

There are 149 functions, from `SUM` and `IF` to `XLOOKUP`, `FILTER` and `SUMIFS`. `=SPARK(B2:M2)` draws its numbers as a small line inside the cell. `tables functions` lists them.

| Write | For |
| --- | --- |
| `=B2*C2`, `=SUM(B2:B9)` | Cells and ranges |
| `=[@quantity]*[@price]` | This row's cells, by heading |
| `=SUM(amount)` | A whole column, by heading |
| `=SUM(prices.csv!amount)` | A column in another file |
| `='Monthly Budget'!B4` | A cell in one of the app's tables |
| `=SUMIN("EUR", amount, issued)` | A total in one currency, at each row's date |
| `=FX("USD", "EUR", "2026-03-31")` | An exchange rate |

Put the name of a file or table in single quotes when it has spaces or marks such as `-` and `/` in it.

A CSV file has no place for a formula, so Tables keeps them beside it, with column widths, formats, filters and the totals under your data:

```bash
tables column invoices.csv in_eur --formula '=SUMIN("EUR",[@amount],[@issued])'
```

```toml
# invoices.view.toml
[[column]]
name = "in_eur"
formula = '=SUMIN("EUR",[@amount],[@issued])'
format = "currency"
currency = "EUR"

[below.2]
currency = "Total"
in_eur = "=SUM(in_eur)"
```

It is plain text, so commit it with the CSV. Other programs still see a clean file with only your data. There is no view file until you need one.

## Settings

Numbers and dates follow your system. To choose for yourself:

```bash
tables config numbers 1.234,56
tables config dates 2026-12-21
tables config currency EUR
```

This only changes how things look and what you can type. Files keep their own style, and scripts always get and give `1234.56` and `2026-12-31`.

A project can have a `.tables.toml` in its top folder, so everyone who works on it gets the same answers:

```toml
currency = "EUR"           # what totals are converted to
rates = "data/rates.csv"   # exchange rates to use before the downloaded ones
                           # or several: ["a.csv", "b.csv"], the first one that has a rate wins

[[folder]]                 # a folder in the app's sidebar
name = "New van"
sheets = ["vans.csv", "trips.csv"]
```

## Development

```bash
cargo run -- invoices.csv
cargo test
```

The tests drive the real interface without a window. Issues and pull requests about files, currencies, the command line or Linux are welcome here. For the rest of the app, please go to [the original](https://github.com/taylorotwell/tables).

## Thanks

To Taylor Otwell for [Tables](https://github.com/taylorotwell/tables), and to the makers of [Rune](https://github.com/anomalyco/rune). The original has no licence yet, so this fork can't offer one either, and there are no packages or downloads: please build it from source.
