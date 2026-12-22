## Tables

Tables is a minimal, native spreadsheet app for macOS. It's like Apple Notes for Excel.

- Over 100 of the functions you already know, from `SUM` and `IF` to `XLOOKUP`.
- Currency, percent and date formats, text styles, and cell colors.
- Sorting, filling, and undo.
- CSV import and export.
- Tables kept on your Mac, or in Dropbox, iCloud Drive or any other folder you choose.
- A built-in MCP server, so you can modify tables from Claude or ChatGPT.

Tables is written in Rust with [Rune](https://github.com/anomalyco/rune).

<p align="center">
<picture>
<source media="(prefers-color-scheme: dark)" srcset="assets/screenshot-dark.png">
<img src="assets/screenshot-light.png" width="750" alt="Tables showing a monthly budget">
</picture>
</p>

## Installing Tables

[Download Tables](https://github.com/taylorotwell/tables/releases/latest/download/Tables.zip), unzip it, and move it to your Applications folder. It requires a Mac with Apple silicon.

## Omarchy

This fork also runs on Linux, and on [Omarchy](https://omarchy.org) it takes on the desktop's look: the current theme's colours, the system font, and square or rounded corners to match your windows. Switching themes recolours the open window.

<p align="center"><img src="assets/screenshot-omarchy.png" width="750" alt="Tables on Omarchy, in the Ethereal theme"></p>

```bash
git clone https://github.com/ruttydm/tables && cd tables && scripts/omarchy.sh
```

That builds Tables, puts it in `~/.local/bin`, and adds it to the launcher. It needs Rust. Run it again to update, or with `--remove` to uninstall; your tables are kept.

To add it to Claude Code there:

```bash
claude mcp add --scope user tables -- ~/.local/bin/tables mcp
```

## Connecting Your Agents

Tables speaks [MCP](https://modelcontextprotocol.io), so an agent can read, create and edit your tables while you watch. Command-Z takes back an agent's edits one step at a time, and agents can't delete a table.

To add Tables to Claude Code:

```bash
claude mcp add --scope user tables -- /Applications/Tables.app/Contents/MacOS/Tables mcp
```

To add Tables to Codex:

```bash
codex mcp add tables -- /Applications/Tables.app/Contents/MacOS/Tables mcp
```

Then ask for something like "Make a table comparing these three quotes". Tables opens by itself if it is closed.
