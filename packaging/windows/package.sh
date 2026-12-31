#!/bin/sh
# Builds every Windows download into target/dist. Runs in the container of packaging/Containerfile.
set -eu
cd "$(dirname "$0")/../.."

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
dist="$PWD/target/dist"
mkdir -p "$dist"

packages() {
    name="adrenaline-$version-windows-$1"
    folder="target/windows/$name"
    rm -rf "$folder" "$dist/$name-portable.zip"
    install -Dm755 "$2" "$folder/Adrenaline.exe"
    install -m644 -t "$folder" LICENSE LICENSE-GPL
    (cd target/windows && zip -qr "$dist/$name-portable.zip" "$name")
    makensis -V2 -WX "-DVERSION=$version" "-DFILES=$PWD/$folder" "-DOUTPUT=$dist/$name-setup.exe" \
        packaging/windows/installer.nsi
}

packaging/windows.sh x64
packages x64 target/Adrenaline.exe
PATH="$PATH:/opt/llvm-mingw/bin" packaging/windows.sh arm64
packages arm64 target/Adrenaline-arm64.exe
ls -l "$dist"
