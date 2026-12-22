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
tables check prices.csv                         # errors, odd values, conversions that don't add up
tables diff prices.csv                          # cell by cell since the last commit
tables render prices.csv --changes -o /tmp/prices.png
```

After an edit run `check` and `diff`. When looks matter, or a table is for a person, `render` it
and look at the picture: changed cells are marked.

## The app

`tables open prices.csv` shows a file in the window, which follows changes to it. The app's own
tables work with every command as `@Title`: `tables show '@Monthly Budget'`.

Statuses: 0 done, 1 `check` or `calc` found a problem, 2 it couldn't be done.
