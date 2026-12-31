#!/bin/sh
# Builds Adrenaline for Windows as a single program. Needs the MinGW-w64 compiler and the Rust target
# x86_64-pc-windows-gnu, or llvm-mingw and aarch64-pc-windows-gnullvm for "arm64".
set -eu
cd "$(dirname "$0")/.."

. packaging/without-local-paths.sh
# Windows comes without the C++ library that Rubber Band needs, so it goes into the program.
if [ "${1:-x64}" = arm64 ]; then
    target=aarch64-pc-windows-gnullvm
    program=target/Adrenaline-arm64.exe
    library=$(aarch64-w64-mingw32-clang++ -print-file-name=libc++.a)
    headers=$(dirname "$library")/../include
    export BINDGEN_EXTRA_CLANG_ARGS_aarch64_pc_windows_gnullvm="--target=aarch64-w64-mingw32 -isystem $headers"
    export CXXSTDLIB_aarch64_pc_windows_gnullvm=static=c++
    export CARGO_TARGET_AARCH64_PC_WINDOWS_GNULLVM_LINKER=aarch64-w64-mingw32-clang
    RUSTFLAGS="$RUSTFLAGS -C target-feature=+crt-static"
    # Opus leaves these out when it does not look for them at run time, although every such processor has them.
    CFLAGS="$CFLAGS -DOPUS_ARM_MAY_HAVE_NEON -DOPUS_ARM_MAY_HAVE_NEON_INTR"
else
    target=x86_64-pc-windows-gnu
    program=target/Adrenaline.exe
    library=$(x86_64-w64-mingw32-g++ -print-file-name=libstdc++.a)
    export CXXSTDLIB_x86_64_pc_windows_gnu=static=stdc++
fi
export RUSTFLAGS="$RUSTFLAGS -L native=$(dirname "$library")"
cargo build --release --locked --target "$target" --target-dir target/windows
install -Dm755 "target/windows/$target/release/adrenaline.exe" "$program"
echo "$PWD/$program is ready."
