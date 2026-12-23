#!/bin/bash
# Builds the network core (core-net) for iOS and packs it as the static xcframework the
# Xcode project links: ios/Vendor/NMCore/NMCore.xcframework.
#
#   ios/Scripts/build-core.sh            device (arm64) + simulator (arm64, x86_64)
#   ios/Scripts/build-core.sh --device   device only
#   ios/Scripts/build-core.sh --check    cargo check for every target, no linking
#
# Needs Xcode (xcodebuild, lipo), Rust stable with rustup, and network access the first
# time so crates can be fetched.
set -euo pipefail

IOS_DIR="$(cd "$(dirname "$0")/.." && pwd)"
ROOT="$(cd "$IOS_DIR/.." && pwd)"
CRATE="$ROOT/core-net"
VENDOR="$IOS_DIR/Vendor/NMCore"
HEADERS="$VENDOR/Headers"
LIB="libnm_core_net_probe.a"

MODE="all"
for arg in "$@"; do
    case "$arg" in
        --device) MODE="device" ;;
        --check) MODE="check" ;;
        *) echo "unknown option: $arg" >&2; exit 2 ;;
    esac
done

command -v cargo >/dev/null 2>&1 || { echo "cargo not found: install Rust from https://rustup.rs" >&2; exit 1; }

# The crate also builds as a cdylib for Android; the static library wanted here is
# requested explicitly, so no extra crate-type has to be declared in Cargo.toml.
build() {
    local target="$1"
    echo "==> $target"
    if [ "$MODE" = "check" ]; then
        (cd "$CRATE" && cargo check --lib --target "$target")
        return
    fi
    (cd "$CRATE" && cargo rustc --release --lib --crate-type staticlib --target "$target")
    ls -la "$CRATE/target/$target/release/$LIB"
}

for target in aarch64-apple-ios aarch64-apple-ios-sim x86_64-apple-ios; do
    case "$target" in
        *-sim | x86_64-*) [ "$MODE" = "device" ] && continue ;;
    esac
    rustup target add "$target" >/dev/null
    build "$target"
done
[ "$MODE" = "check" ] && { echo "cargo check passed for every target"; exit 0; }

STAGE="$(mktemp -d)"
trap 'rm -rf "$STAGE"' EXIT
cp "$CRATE/target/aarch64-apple-ios/release/$LIB" "$STAGE/libNMCore-ios.a"

# `xcodebuild -create-xcframework` copies the headers, and with them the module map,
# into each slice: that is where Xcode looks to make `import NMCore` work.
rm -rf "$VENDOR/NMCore.xcframework"
if [ "$MODE" = "all" ]; then
    lipo -create \
        "$CRATE/target/aarch64-apple-ios-sim/release/$LIB" \
        "$CRATE/target/x86_64-apple-ios/release/$LIB" \
        -output "$STAGE/libNMCore-sim.a"
    xcodebuild -create-xcframework \
        -library "$STAGE/libNMCore-ios.a" -headers "$HEADERS" \
        -library "$STAGE/libNMCore-sim.a" -headers "$HEADERS" \
        -output "$VENDOR/NMCore.xcframework" >/dev/null
else
    xcodebuild -create-xcframework \
        -library "$STAGE/libNMCore-ios.a" -headers "$HEADERS" \
        -output "$VENDOR/NMCore.xcframework" >/dev/null
fi

echo "Created $VENDOR/NMCore.xcframework"
find "$VENDOR/NMCore.xcframework" -maxdepth 2 | sort
