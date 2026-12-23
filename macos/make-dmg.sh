#!/usr/bin/env bash
# Packs release/Nemo desktop.app into a signed-ready DMG on macOS.
#   ./make-dmg.sh                 ad-hoc signed app + UDZO DMG
#   ./make-dmg.sh --skip-build    reuse an existing release/Nemo desktop.app
set -euo pipefail

MACOS_DIR="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$MACOS_DIR/.." && pwd)"
APP="$ROOT/release/Nemo desktop.app"
DMG="$ROOT/release/${NM_DMG_NAME:-Nemo desktop-1.1.2.dmg}"
SKIP=0
for arg in "$@"; do
    case "$arg" in
        --skip-build) SKIP=1 ;;
        *) echo "unknown option: $arg" >&2; exit 2 ;;
    esac
done

[ "$(uname -s)" = "Darwin" ] || { echo "DMG 打包需要 macOS（hdiutil 仅 Apple 系统提供）。" >&2; exit 1; }
[ "$SKIP" = 1 ] || "$MACOS_DIR/build.sh" --skip-core
[ -d "$APP" ] || { echo "未找到 $APP，请先运行 ./build.sh" >&2; exit 1; }

rm -f "$DMG"
hdiutil create -volname "Nemo desktop" \
    -srcfolder "$APP" \
    -ov -format UDZO "$DMG"
echo "Created $DMG"
ls -lh "$DMG"
