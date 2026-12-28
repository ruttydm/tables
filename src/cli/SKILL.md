---
name: tables
description: Read, query, edit, check and draw CSV files and spreadsheets with the `tables` command. Use for any CSV or TSV file - totals, filters, amounts in several currencies, exchange rates, formulas, checking a table for mistakes, seeing what changed in one, or looking at one as a picture - and for the tables in the Tables app.
---

# Tables

`tables` works on CSV and TSV files in place. It keeps their separators, quotes, line endings and
number style, so an edit changes only the cells it names. Prefer it to rewriting a CSV with a
script, and to `awk` or `cut`, which break on quoted commas.

`tables help` lists the commands and `tables help COMMAND` explains one.

## Look before you edit

```bash
tables columns prices.csv                       # names, types, currencies
tables show prices.csv --where currency=USD --sort -amount
tables show prices.csv --cols name,price --json # exact values
tables sum payments.csv amount --by currency
tables calc payments.csv '=SUMIFS(amount, status, "paid")'
```

Columns go by their headings. Tests are `=`, `!=`, `>`, `>=`, `<`, `<=`, `~` (contains) and `!~`.
Without `--json`, `--csv` or `--raw`, numbers and dates are in the person's own style, which may
be `1.234,56`. Use `--json` when you will calculate with them.

## Edit

```bash
tables set prices.csv price=4.85 --where name=Alpha
tables set prices.csv C7=12
tables add prices.csv name=Delta currency=EUR price=12.5
tables delete prices.csv --where quantity=0 --all
tables column prices.csv value --formula '=[@quantity]*[@price]'
```

- Write numbers as `1234.56` and dates as `2026-12-21`. They are stored the way the column has them.
- A change that reaches more than one row needs `--all`. Try it with `--dry-run` first.
- Formulas, column widths and totals under the data are kept in `prices.view.toml` beside the file.
  Commit it with the file. The CSV only ever holds data.

## Currencies

An amount carries its currency, from a currency column, from its heading (`amount_eur`) or as
typed (`€5`, `12 USD`). Adding different currencies is an error, `#CUR!`, never a wrong number.

```bash
tables sum payments.csv amount --in EUR --date booking_date
tables calc payments.csv '=SUMIN("EUR", amount, booking_date)'
tables fx 250 USD EUR 2026-03-31
```

Each amount is converted at the last rate on or before its own date. The output says which rates
were used and what couldn't be converted: pass that on, and don't fill a gap with a guess. With
no rates yet, ask the person before running `tables fx update`, which downloads them.

## Check your work

```bash
tables check prices.csv                         # errors (cells, cards, charts), odd values, conversions
tables diff prices.csv                          # cell by cell since the last commit
tables render prices.csv --changes -o /tmp/prices.png
```

After an edit run `check` and `diff`. When looks matter, or a table is for a person, `render` it
and look at the picture: changed cells are marked.

## Make it look good

For a table a person will read, add a title, a few cards and a chart or two. None of it touches
the CSV: it goes in `prices.view.toml`.

```bash
tables look prices.csv --title Prices --note 'Updated weekly' --accent accent --stripes on --lines off --freeze 1
tables set prices.csv A+2=Total 'D+2==SUM(value)'          # rows under the data
tables style prices.csv A+2:D+2 --bold --fill accent --line above
tables card prices.csv 'Worth today' '={D+2}' --note '=COUNTA(name)&" things"' --color accent
tables chart prices.csv 'By kind' --kind donut --labels '=UNIQUE(kind)' --values '=SUMIFS(value,kind,UNIQUE(kind))'
tables chart prices.csv 'Per month' --kind columns --labels month --values in --values out --names In,Out
tables column prices.csv value --title Value --show bars    # or heat, signs
tables column prices.csv status --title Status --badges paid=green,late=red
tables column prices.csv status --choices open,paid,late    # what a person can pick from
tables column prices.csv note --wrap --width 300            # long text on several lines
tables column prices.csv source --show links                # names of files that open on a click
tables rule prices.csv --on status --when '= late' --row --fill red
tables rule prices.csv --on value --when '< 0' --color red
```

- `B+2` is the second row under the data, and `{B+2}` that cell in a formula. Use them and not
  `B31`, which points elsewhere once a row is added.
- Charts are `bars`, `columns`, `line`, `donut` or `scatter` (`--values across --values up`). A
  plain column name draws the rows in view.
- `bars` keep the order you give and show the first ones that fit. Sort them, biggest first, with
  `SORTBY` for the labels and `SORT` for the values.
- A card's note may take two lines and the note under the title three. The rest is cut off.
- A colour that means good or bad follows the number: `tables rule` for cells, `--signs value` for a
  card. Never paint a figure red by hand, for it stays red when the figure turns.
- `tables card … --link other.csv` opens the file a figure comes from.
- Colours: gray, red, orange, yellow, green, teal, blue, purple, pink, and accent, which follows
  the person's theme. Keep red and orange for what needs attention.
  A fill also comes in `pale`, `medium` and `deep`: `--fill 'deep blue'`.
- `=SPARK(B2:M2)` as a column's formula, or `=SPARK(@jan, @feb, @mar)`, draws each row's numbers as
  a small line in its cell.
- A command on the same card or chart again changes it. `--remove` takes it away.
- `render` it in `--theme light` and `--theme dark`, and look for cut off text.

## Over time, in folders, and for others

```bash
tables snapshot net-worth.csv                   # the cards' figures, as today's row in net-worth.history.csv
tables chart net-worth.csv 'Over time' --kind line --labels "='net-worth.history.csv'!date" --values "='net-worth.history.csv'![Net worth]"
tables folder add Studio rent.csv market.csv    # a group in the app's list; files stay where they are
tables export prices.csv -o prices.xlsx         # or .pdf, .csv; --where and --cols choose what goes in
```

- Take a snapshot after updating a table that has a history. A second one on a day replaces the first.
- Folders are in the project's `.tables.toml`. `tables folder` lists them.

## The app

`tables open prices.csv` shows a file in the window, which follows changes to it. The app's own
tables work with every command as `@Title`: `tables show '@Monthly Budget'`.

Statuses: 0 done, 1 `check` or `calc` found a problem, 2 it couldn't be done.
