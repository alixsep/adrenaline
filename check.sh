#!/bin/sh
# Runs every check. Cargo never deletes outdated build files, so development builds start over once they outgrow the limit.
set -eu
cd "$(dirname "$0")"
limit_mb="${BUILD_LIMIT_MB:-5000}"

cargo fmt -p adrenaline -p adrenaline-core -p adrenaline-ui --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

if [ "$(du -sm target/debug | cut -f1)" -gt "$limit_mb" ]; then
    cargo clean --profile dev
fi
