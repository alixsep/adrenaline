#!/bin/sh
# Builds Adrenaline and adds it to the application menu of the current user, or removes it with --remove.
set -eu
cd "$(dirname "$0")/.."

prefix="$HOME/.local"
entry="$prefix/share/applications/adrenaline.desktop"

if [ "${1:-}" = "--remove" ]; then
    rm -f "$prefix/bin/adrenaline" "$entry" "$prefix/share/metainfo/io.github.alixsep.adrenaline.metainfo.xml" \
        "$HOME/.config/autostart/Adrenaline.desktop" "$prefix"/share/icons/hicolor/*/apps/adrenaline*.svg
    exit
fi

. packaging/without-local-paths.sh
. packaging/linux/files.sh
cargo build --release --locked
install_files target/release/adrenaline "$prefix"
sed -i "s|^Exec=.*|Exec=\"$prefix/bin/adrenaline\"|" "$entry"
echo "Adrenaline is in your application menu."
