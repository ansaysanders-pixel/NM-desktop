#!/usr/bin/env bash
# Builds the macOS .app bundle on macOS (Xcode Command Line Tools required).
#   ./build.sh                 full build (core + Swift + app bundle)
#   ./build.sh --skip-core     reuse macos/NemoDesktopMac/Vendor/NMCore/lib/libNMCore.a
set -euo pipefail

MACOS_DIR="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$MACOS_DIR/.." && pwd)"
SKIP_CORE=0
for arg in "$@"; do
    case "$arg" in
        --skip-core) SKIP_CORE=1 ;;
        *) echo "unknown option: $arg" >&2; exit 2 ;;
    esac
done

command -v swift >/dev/null 2>&1 || { echo "Swift toolchain not found; run this script on macOS with Xcode CLT installed." >&2; exit 1; }
[ "$SKIP_CORE" = 1 ] || "$MACOS_DIR/Scripts/build-core.sh"

# Native macOS headless agent CLI (optional but useful for servers/NAS).
(cd "$ROOT/core-net" && cargo build --release --bin agent --bin session)
cp "$ROOT/core-net/target/release/agent" "$ROOT/release/nm-agent-macos" 2>/dev/null || true
cp "$ROOT/core-net/target/release/session" "$ROOT/release/nm-session-macos" 2>/dev/null || true

cd "$MACOS_DIR"
# Build universal (Apple Silicon + Intel) by default; override with NM_SWIFT_ARCHES="arm64".
ARCH_FLAGS=""
for arch in ${NM_SWIFT_ARCHES:-arm64 x86_64}; do ARCH_FLAGS="$ARCH_FLAGS --arch $arch"; done
# shellcheck disable=SC2086
swift build -c release $ARCH_FLAGS
BIN="$MACOS_DIR/.build/release/NemoDesktopMac"
[ -f "$BIN" ] || BIN="$MACOS_DIR/.build/apple/Products/Release/NemoDesktopMac"
[ -f "$BIN" ] || { echo "Swift executable not found" >&2; exit 1; }

APP="$ROOT/release/Nemo desktop.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$BIN" "$APP/Contents/MacOS/NemoDesktopMac"
cp "$MACOS_DIR/NemoDesktopMac/Info.plist" "$APP/Contents/Info.plist"
cp -R "$MACOS_DIR/NemoDesktopMac/Resources/." "$APP/Contents/Resources/"

# Ad-hoc signature is enough for local use; notarization requires an Apple Developer team.
if command -v codesign >/dev/null 2>&1; then
    codesign --force --deep --sign - \
        --entitlements "$MACOS_DIR/NemoDesktopMac/NemoDesktopMac.entitlements" \
        "$APP"
fi
echo "Built $APP"
if [ -f "$MACOS_DIR/make-dmg.sh" ] && [ "${NM_SKIP_DMG:-0}" != "1" ]; then
    "$MACOS_DIR/make-dmg.sh" --skip-build
fi
