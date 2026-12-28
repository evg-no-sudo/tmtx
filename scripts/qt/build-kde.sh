#!/usr/bin/env bash
# Optimized local build for the battery comparison, no installation.
set -euo pipefail
cd "$(dirname "$0")/../.."
export CARGO_PROFILE_RELEASE_LTO=off CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16
export CARGO_PROFILE_RELEASE_DEBUG=0 CARGO_PROFILE_RELEASE_OPT_LEVEL=2
export BUILD_JOBS="${BUILD_JOBS:-8}"
bash scripts/qt/build.sh Release
