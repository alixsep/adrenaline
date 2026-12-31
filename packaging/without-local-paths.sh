# Keeps the folders of this computer out of the finished program.
home="${CARGO_HOME:-$HOME/.cargo}"
export RUSTFLAGS="--remap-path-prefix=$home=cargo --remap-path-prefix=$PWD=adrenaline"
export CFLAGS="-ffile-prefix-map=$home=cargo -ffile-prefix-map=$PWD=adrenaline"
export CXXFLAGS="$CFLAGS"
