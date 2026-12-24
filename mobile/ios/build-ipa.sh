#!/usr/bin/env bash
# Builds the iOS app of the BSXX player as an unsigned IPA. Runs on macOS
# with Xcode and the Rust target aarch64-apple-ios.
#
#   mobile/ios/build-ipa.sh OUT.ipa [VERSION]
#
# The IPA is not signed with a certificate (only ad hoc); a sideloading
# tool (AltStore, SideStore, Sideloadly) signs it with the user's Apple ID
# when it installs it.
set -euo pipefail

OUT=$(cd "$(dirname "${1:?usage: build-ipa.sh OUT.ipa [VERSION]}")" && pwd)/$(basename "$1")
VERSION=${2:-0.1.0}
VERSION=${VERSION#v}
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
TARGET=aarch64-apple-ios
export IPHONEOS_DEPLOYMENT_TARGET=14.0
export CFLAGS_aarch64_apple_ios="-include $HERE/no-system.h"

(cd "$ROOT" && cargo build --release --locked -p bsxx-player --bin bsxx-player --target "$TARGET")

WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT
APP="$WORK/Payload/bsxx-rs.app"
mkdir -p "$APP"
cp "$ROOT/target/$TARGET/release/bsxx-player" "$APP/bsxx-player"
strip -x "$APP/bsxx-player" 2>/dev/null || true
cp "$HERE/Info.plist" "$APP/Info.plist"
plutil -replace CFBundleShortVersionString -string "$VERSION" "$APP/Info.plist"
plutil -replace CFBundleVersion -string "$VERSION" "$APP/Info.plist"

# The icon: actool compiles the asset catalog and says which keys to add.
xcrun actool "$HERE/Assets.xcassets" --compile "$APP" --platform iphoneos \
    --minimum-deployment-target "$IPHONEOS_DEPLOYMENT_TARGET" \
    --app-icon AppIcon --target-device iphone --target-device ipad \
    --output-partial-info-plist "$WORK/icon.plist" >/dev/null
/usr/libexec/PlistBuddy -c "Merge $WORK/icon.plist" "$APP/Info.plist"
plutil -convert binary1 "$APP/Info.plist"
printf 'APPL????' > "$APP/PkgInfo"
# An ad-hoc signature only (no certificate): some installers want one; the
# sideloading tools replace it with the user's.
codesign --force --sign - --timestamp=none "$APP"

rm -f "$OUT"
(cd "$WORK" && zip -qry "$OUT" Payload)
echo "built $OUT"
