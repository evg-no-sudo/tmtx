set -eu
source scripts/qt/env.sh
export HOME=$ROOT/deps/home
mkdir -p "$HOME"
for folder in rust rust/cbindgen_runner; do cargo fetch --locked --manifest-path "src/$folder/Cargo.toml"; done
