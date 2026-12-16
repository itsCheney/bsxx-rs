#!/usr/bin/env bash
# Builds the Android app (an APK) of the BSXX player.
#
# Needs: the Android SDK (ANDROID_HOME, with build-tools and a platform),
# the NDK (ANDROID_NDK_HOME), cargo-ndk, and the Rust targets
# aarch64-linux-android, armv7-linux-androideabi and x86_64-linux-android.
#
#   mobile/android/build-apk.sh OUT.apk [VERSION]
#
# Signing: APK_KEYSTORE (a .jks/.p12 file), APK_KEYSTORE_PASS and
# APK_KEY_ALIAS when set; otherwise a new key is made for this build, so an
# installed copy has to be removed before a build signed with another key
# goes on (the saves are in the game folders and stay).
set -euo pipefail

OUT=$(realpath -m "${1:?usage: build-apk.sh OUT.apk [VERSION]}")
VERSION=${2:-0.1.0}
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
: "${ANDROID_HOME:?set ANDROID_HOME}"
: "${ANDROID_NDK_HOME:?set ANDROID_NDK_HOME}"
API=34
BT=$(ls -d "$ANDROID_HOME"/build-tools/* | sort -V | tail -n 1)
PLATFORM="$ANDROID_HOME/platforms/android-$API/android.jar"
[ -f "$PLATFORM" ] || PLATFORM=$(ls "$ANDROID_HOME"/platforms/android-*/android.jar | sort -V | tail -n 1)
ABIS=${ABIS:-"arm64-v8a armeabi-v7a x86_64"}

WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT

# The native library, one per ABI. 16 KB pages for newer devices.
targets=()
for a in $ABIS; do targets+=(-t "$a"); done
(cd "$ROOT" && RUSTFLAGS="${RUSTFLAGS:-} -C link-arg=-Wl,-z,max-page-size=16384" \
    cargo ndk "${targets[@]}" -P 26 -o "$WORK/apk/lib" build --release --locked -p bsxx-android)

# versionCode from the version: 0.1.0 -> 100, 1.2.3 -> 10203.
IFS=. read -r MA MI PA <<<"${VERSION#v}"
CODE=$(( ${MA:-0} * 10000 + ${MI:-0} * 100 + ${PA%%[!0-9]*} ))
[ "$CODE" -gt 0 ] || CODE=1
sed -e "s/android:versionCode=\"[0-9]*\"/android:versionCode=\"$CODE\"/" \
    -e "s/android:versionName=\"[^\"]*\"/android:versionName=\"${VERSION#v}\"/" \
    "$HERE/AndroidManifest.xml" > "$WORK/AndroidManifest.xml"

"$BT/aapt2" compile --dir "$HERE/res" -o "$WORK/res.zip"
"$BT/aapt2" link -o "$WORK/base.apk" -I "$PLATFORM" \
    --manifest "$WORK/AndroidManifest.xml" "$WORK/res.zip"
(cd "$WORK/apk" && zip -qr "$WORK/base.apk" lib)
"$BT/zipalign" -f -p 4 "$WORK/base.apk" "$WORK/aligned.apk"

# The password goes to the tools through the environment, never on a
# command line.
if [ -n "${APK_KEYSTORE:-}" ]; then
    KS=$APK_KEYSTORE
    : "${APK_KEYSTORE_PASS:?set APK_KEYSTORE_PASS}"
    ALIAS=${APK_KEY_ALIAS:-bsxx}
else
    KS="$WORK/build.jks"
    APK_KEYSTORE_PASS=$(head -c 18 /dev/urandom | base64)
    ALIAS=bsxx
    export APK_KEYSTORE_PASS
    keytool -genkeypair -keystore "$KS" -storepass:env APK_KEYSTORE_PASS \
        -keypass:env APK_KEYSTORE_PASS -alias "$ALIAS" -keyalg RSA -keysize 2048 \
        -validity 10000 -dname "CN=bsxx-rs" >/dev/null 2>&1
fi
export APK_KEYSTORE_PASS
"$BT/apksigner" sign --ks "$KS" --ks-pass env:APK_KEYSTORE_PASS --ks-key-alias "$ALIAS" \
    --out "$OUT" "$WORK/aligned.apk"
"$BT/apksigner" verify "$OUT"
echo "built $OUT"
