export ROOT="$PWD" PATH="$PWD/tools/usr/bin:$PWD/tools/bin:/usr/bin" LD_LIBRARY_PATH="$PWD/tools/usr/lib:$PWD/tools/lib" PKG_CONFIG_PATH="$PWD/tools/lib/pkgconfig" CARGO_HOME="$PWD/deps/cargo" CARGO_BUILD_JOBS=10 RUST_MIN_STACK=16777216
export LIBCLANG_PATH="$ROOT/tools/usr/lib/llvm20/lib" CLANG_PATH="$ROOT/tools/usr/lib/llvm20/bin/clang"
export BINDGEN_EXTRA_CLANG_ARGS="-resource-dir=$ROOT/tools/usr/lib/llvm20/lib/clang/20"
if [[ -d "$ROOT/tools/usr/lib/llvm-18" ]]; then
  export MINT_LIB="$ROOT/tools/usr/lib/x86_64-linux-gnu"
  export QT_ROOT="$ROOT/tools/qt"
  export LD_LIBRARY_PATH="$MINT_LIB:$LD_LIBRARY_PATH:$QT_ROOT/lib:$QT_ROOT"
  export CMAKE_PREFIX_PATH="$QT_ROOT:$ROOT/tools/usr"
  export PKG_CONFIG_PATH="$PKG_CONFIG_PATH:$MINT_LIB/pkgconfig"
  export LIBCLANG_PATH="$MINT_LIB" CLANG_PATH="$ROOT/tools/usr/bin/clang-18"
  export BINDGEN_EXTRA_CLANG_ARGS="-resource-dir=$ROOT/tools/usr/lib/llvm-18/lib/clang/18"
  export CPATH="$ROOT/tools/usr/include:$ROOT/tools/usr/include/x86_64-linux-gnu"
  export LIBRARY_PATH="$MINT_LIB"
  export OPENSSL_LIB_DIR="$MINT_LIB" OPENSSL_INCLUDE_DIR="$ROOT/tools/usr/include"
fi
