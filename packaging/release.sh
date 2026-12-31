#!/bin/sh
# Builds the downloads for linux or windows into target/dist, in the same container here and on GitHub.
set -eu
cd "$(dirname "$0")/.."

system="$1"
engine=${ENGINE:-$(command -v podman || command -v docker)}
"$engine" build --network host --target "$system" --tag "adrenaline-$system" --file packaging/Containerfile .
"$engine" run --rm --network host --security-opt label=disable --volume "$PWD:/source" --workdir /source \
    "adrenaline-$system" "packaging/$system/package.sh"
