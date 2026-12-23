#!/usr/bin/env bash
# Builds the Rust network core (core-net) as a universal macOS static library:
#   macos/NemoDesktopMac/Vendor/NMCore/lib/libNMCore.a
#
# On macOS: native cargo + lipo.
# On Windows: cross-compiles with the Android NDK clang + the minimal Apple
# header shim in macos/sdk-shim, then joins the two Mach-O slices with
# make-universal.py. `--check` only type-checks both targets.
set -euo pipefail

MACOS_DIR="$(cd "$(dirname "$0")/.." && pwd)"
ROOT="$(cd "$MACOS_DIR/.." && pwd)"
CRATE="$ROOT/core-net"
OUT="$MACOS_DIR/NemoDesktopMac/Vendor/NMCore/lib/libNMCore.a"
CHECK=0
for arg in "$@"; do
    case "$arg" in
        --check) CHECK=1 ;;
        *) echo "unknown option: $arg" >&2; exit 2 ;;
    esac
done

if [ "$(uname -s)" = "Darwin" ]; then
    echo "==> native macOS core build"
    TARGETS=${NM_MACOS_CORE_TARGETS:-"aarch64-apple-darwin x86_64-apple-darwin"}
    TARGET_LIBS=()
    for target in $TARGETS; do
        rustup target add "$target" >/dev/null
        (cd "$CRATE" && cargo rustc --release --lib --crate-type staticlib --target "$target")
        TARGET_LIBS+=("$CRATE/target/$target/release/libnm_core_net_probe.a")
    done
    [ "$CHECK" = 1 ] && exit 0
    mkdir -p "$(dirname "$OUT")"
    if [ "${#TARGET_LIBS[@]}" -eq 1 ]; then
        cp "${TARGET_LIBS[0]}" "$OUT"
    else
        lipo -create "${TARGET_LIBS[@]}" -output "$OUT"
    fi
    echo "Created $OUT"
    exit 0
fi

# Cross-compilation from Windows / Linux is no longer bundled: it required local
# vendored crates.io patches (macos/vendor/), which have been removed from this repo.
# Build the macOS core natively on macOS or via GitHub Actions instead.
echo "error: macOS cross-compilation from Windows/Linux requires removed macos/vendor patches." >&2
echo "Run macos/build.sh on macOS or use .github/workflows/release.yml instead." >&2
exit 1

NDK_DIR="${ANDROID_NDK_HOME:-$ROOT/.toolchains/android/ndk/27.2.12479018}"
LLVM="$NDK_DIR/toolchains/llvm/prebuilt/windows-x86_64"
if [ ! -f "$LLVM/bin/clang.exe" ]; then
    LLVM="$NDK_DIR/toolchains/llvm/prebuilt/linux-x86_64"
fi
CLANG="$LLVM/bin/clang"
AR="$LLVM/bin/llvm-ar"
[ -f "$CLANG.exe" ] && CLANG="$CLANG.exe"
[ -f "$AR.exe" ] && AR="$AR.exe"
SHIM="$MACOS_DIR/sdk-shim/include"
CLANG_INC="$LLVM/lib/clang/18/include"
[ -d "$CLANG_INC" ] || CLANG_INC="$(dirname "$CLANG")/../lib/clang/18/include"
# clang.exe on Windows expects drive paths (C:/...), not MSYS /c/... paths.
if command -v cygpath >/dev/null 2>&1; then
    SHIM="$(cygpath -m "$SHIM")"
    CLANG_INC="$(cygpath -m "$CLANG_INC")"
    MACOS_DIR_WIN="$(cygpath -m "$MACOS_DIR")"
    ROOT_WIN="$(cygpath -m "$ROOT")"
else
    MACOS_DIR_WIN="$MACOS_DIR"
    ROOT_WIN="$ROOT"
fi

for target in aarch64-apple-darwin x86_64-apple-darwin; do
    rustup target add "$target" >/dev/null
    case "$target" in
        aarch64-*) TRIPLE="arm64-apple-macosx11.0"; VAR="CC_aarch64_apple_darwin"; FLAG="CFLAGS_aarch64_apple_darwin"; ARVAR="AR_aarch64_apple_darwin" ;;
        x86_64-*)  TRIPLE="x86_64-apple-macosx11.0"; VAR="CC_x86_64_apple_darwin"; FLAG="CFLAGS_x86_64_apple_darwin"; ARVAR="AR_x86_64_apple_darwin" ;;
    esac
    echo "==> $target"
    CF="--target=$TRIPLE -DRING_CORE_NOSTDLIBINC -isystem $SHIM -isystem $CLANG_INC"
    if [ "$CHECK" = 1 ]; then
        (cd "$CRATE" && env "$VAR=$CLANG" "$FLAG=$CF" "$ARVAR=$AR" \
            cargo --config "patch.crates-io.iroh-relay.path=\"$MACOS_DIR_WIN/vendor/iroh-relay\"" \
                  --config "patch.crates-io.iroh.path=\"$MACOS_DIR_WIN/vendor/iroh\"" \
            check --release --lib --bins --target "$target" --offline)
    else
        (cd "$CRATE" && env "$VAR=$CLANG" "$FLAG=$CF" "$ARVAR=$AR" \
            cargo --config "patch.crates-io.iroh-relay.path=\"$MACOS_DIR_WIN/vendor/iroh-relay\"" \
                  --config "patch.crates-io.iroh.path=\"$MACOS_DIR_WIN/vendor/iroh\"" \
            rustc --release --lib --crate-type staticlib --target "$target" --offline)
    fi
done
[ "$CHECK" = 1 ] && { echo "macOS cross-check passed for both targets"; exit 0; }

python "$MACOS_DIR/Scripts/make-universal.py" \
    "$CRATE/target/aarch64-apple-darwin/release/libnm_core_net_probe.a" \
    "$CRATE/target/x86_64-apple-darwin/release/libnm_core_net_probe.a" \
    "$OUT"
cp "$OUT" "$ROOT_WIN/release/libNMCore-macos-universal.a"
echo "Created $OUT"
