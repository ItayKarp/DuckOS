#!/bin/sh
# Builds DACOS for the player (TempoTec Variations V1: Ingenic X1600E,
# MIPS32r2, little-endian, hard-float, stock glibc 2.22).
#
#   os/build-mips.sh           build the `dacos` binary
#   os/build-mips.sh check     only compile-check every on-device crate (fast)
#
# Needs, once:
#   rustup toolchain install nightly-2026-12-17 --profile minimal --component rust-src
#   zig (0.17 was used), for linking: `brew install zig`
#
# The target is Tier 3 in Rust: there is no prebuilt standard library, so it
# is built from source here (-Zbuild-std), which needs a nightly toolchain.
# The nightly is pinned on purpose: LLVM's MIPS backend gets little testing
# upstream, so a new nightly is a change to verify, not a routine update.
#
# Nothing here touches the player. The result is a file on the Mac.
set -eu

NIGHTLY=nightly-2026-12-17
TARGET=mipsel-unknown-linux-gnu
# Everything meant to run on the player. The simulator and the Mac companion
# are left out.
CRATES="-p dacos-events -p dacos-rec -p dacos-library -p dacos-fetch -p dacos-daily -p dacos-ui-model -p dacos-ui -p dacos"

cd "$(dirname "$0")/.."

if ! rustup toolchain list | grep -q "^$NIGHTLY"; then
  echo "missing toolchain: rustup toolchain install $NIGHTLY --profile minimal --component rust-src" >&2
  exit 1
fi

# `ring`, which checks signatures and secure connections, is partly in C.
CC_mipsel_unknown_linux_gnu="$PWD/os/toolchain/zig-cc-mipsel"
AR_mipsel_unknown_linux_gnu="$PWD/os/toolchain/zig-ar"
export CC_mipsel_unknown_linux_gnu AR_mipsel_unknown_linux_gnu

run() {
  cargo "+$NIGHTLY" "$@" -Zbuild-std=std,panic_abort --target "$TARGET" --target-dir target/mips
}

case "${1:-build}" in
  check)
    # Library and binary code, and the test code too: it must at least compile.
    run check --tests $CRATES
    echo "ok: every on-device crate compiles for $TARGET"
    ;;
  build)
    if ! command -v zig >/dev/null; then
      echo "missing linker: install zig (brew install zig)" >&2
      exit 1
    fi
    run build --release -p dacos
    out="target/mips/$TARGET/release/dacos"
    echo
    echo "built: $out"
    file "$out"
    ls -l "$out" | awk '{printf "size:  %.2f MB\n", $5 / 1048576}'
    echo
    echo "First thing to run on the player:  ./dacos selftest"
    ;;
  *)
    echo "usage: os/build-mips.sh [check|build]" >&2
    exit 64
    ;;
esac
