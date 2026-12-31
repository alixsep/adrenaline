#!/bin/sh
# Builds every Linux download into target/dist. Runs in the container of packaging/Containerfile.
set -eu
cd "$(dirname "$0")/../.."

. packaging/without-local-paths.sh
. packaging/linux/files.sh
machine=$(uname -m)
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
ARCH=$(dpkg --print-architecture)
export VERSION ARCH
build=target/linux
name="adrenaline-$VERSION-linux-$machine"

cargo build --release --locked --target-dir "$build"

rm -rf "$build/stage" "$build/$name"
install_files "$build/release/adrenaline" "$build/stage/usr"
install -Dm644 -t "$build/stage/usr/share/licenses/adrenaline" LICENSE LICENSE-GPL
desktop-file-validate "$build/stage/usr/share/applications/adrenaline.desktop"
appstreamcli validate --no-net "$build"/stage/usr/share/metainfo/*.xml

mkdir -p target/dist
cp -r "$build/stage/usr" "$build/$name"
tar -C "$build" --owner=0 --group=0 -czf "target/dist/$name.tar.gz" "$name"
for format in deb rpm pkg.tar.zst; do
    echo "$format" > "$build/package.$format"
done
nfpm package -f packaging/linux/nfpm.yaml -p deb -t "target/dist/$name.deb"
nfpm package -f packaging/linux/nfpm.yaml -p rpm -t "target/dist/$name.rpm"
nfpm package -f packaging/linux/nfpm.yaml -p archlinux -t "target/dist/$name.pkg.tar.zst"

cd "$build/stage"
ln -s usr/bin/adrenaline AppRun
ln -s usr/share/applications/adrenaline.desktop .
ln -s usr/share/icons/hicolor/scalable/apps/adrenaline.svg .
ln -s adrenaline.svg .DirIcon
cd ../../dist
ARCH="$machine" appimagetool --appimage-extract-and-run --no-appstream --runtime-file /opt/appimage-runtime \
    --updateinformation "gh-releases-zsync|alixsep|adrenaline|latest|adrenaline-*-linux-$machine.AppImage.zsync" \
    ../linux/stage "$name.AppImage"
ls -l
