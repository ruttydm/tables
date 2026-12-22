#!/bin/bash
# Builds Tables on Omarchy, or any Linux desktop, and installs it for this user.
set -euo pipefail
cd "$(dirname "$0")/.."
bin=$HOME/.local/bin/tables
data=${XDG_DATA_HOME:-$HOME/.local/share}
entry=$data/applications/app.tables.desktop
icon=$data/icons/hicolor/512x512/apps/app.tables.png

if [ "${1:-}" = --remove ]; then
  rm -f "$bin" "$entry" "$icon"
  exit
fi

if ! command -v cargo >/dev/null; then
  echo "Tables is built with Rust. Install it with: omarchy install dev-env rust" >&2
  exit 1
fi
cargo build --release --locked
target=$(cargo metadata --format-version 1 --no-deps --locked | sed 's/.*"target_directory":"\([^"]*\)".*/\1/')

install -Dm755 "$target/release/tables" "$bin"
install -Dm644 assets/icon.png "$icon"
mkdir -p "$(dirname "$entry")"
cat > "$entry" <<ENTRY
[Desktop Entry]
Type=Application
Name=Tables
Comment=A small, quick spreadsheet
Exec="$bin" %F
Icon=app.tables
Terminal=false
MimeType=text/csv;text/tab-separated-values;
Categories=Office;Spreadsheet;
Keywords=spreadsheet;csv;table;
StartupWMClass=app.tables
ENTRY
update-desktop-database "$data/applications" 2>/dev/null || true
echo "Tables is in the launcher, and at $bin"
case ":$PATH:" in
  *":$HOME/.local/bin:"*) ;;
  *) echo "Add ~/.local/bin to your PATH to use it from a terminal." ;;
esac
echo "Next, if you like:"
echo "  tables fx update         fetch exchange rates from the European Central Bank"
echo "  tables skill --install   teach your coding agents the command line"
