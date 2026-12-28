#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
if [[ -x tools/bin/cargo && -d deps/qa10-ui-cargo ]]; then
    export PATH="$PWD/tools/bin:$PATH" CARGO_HOME="$PWD/deps/qa10-ui-cargo"
    export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/deps/qa10-ui-target}"
fi
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/rust-ui/target}"
export CARGO_PROFILE_DEV_DEBUG=0
cargo test --manifest-path rust-ui/Cargo.toml --locked
cargo build --manifest-path rust-ui/Cargo.toml --locked
mkdir -p release/rust
strip --strip-unneeded -o release/rust/tmtx "$CARGO_TARGET_DIR/debug/tmtx"
strip --strip-unneeded -o release/rust/tmtx-install "$CARGO_TARGET_DIR/debug/tmtx-install"
if readelf -d release/rust/tmtx | grep -Eq 'libQt|libtelematrix'; then exit 1; fi
python3 packaging/rust/remap.py release/rust/tmtx release/rust/tmtx-install
