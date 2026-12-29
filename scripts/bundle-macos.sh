#!/bin/sh
# Build dist/QuickCrop.app.
#
# macOS ties the Screen Recording permission to the signing certificate, so the
# app is signed with the "QuickCrop" certificate when the keychain has it
# (override with QUICKCROP_SIGN_IDENTITY). An ad hoc signature works too, but
# then the permission is lost on every build.
set -eu
cd "$(dirname "$0")/.."
if [ "${QUICKCROP_UNIVERSAL:-0}" = 1 ]; then
    for arch in aarch64 x86_64; do
        cargo build --locked --profile compact --no-default-features --target "$arch-apple-darwin"
    done
else
    cargo build --locked --profile compact --no-default-features
fi
identity=${QUICKCROP_SIGN_IDENTITY:-}
if [ -z "$identity" ]; then
    if security find-identity -p codesigning | grep -q '"QuickCrop"'; then
        identity="QuickCrop"
    else
        identity=-
        echo "warning: no \"QuickCrop\" certificate, signing ad hoc" >&2
    fi
fi
app=dist/QuickCrop.app
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp packaging/Info.plist "$app/Contents/Info.plist"
cp packaging/QuickCrop.icns "$app/Contents/Resources/QuickCrop.icns"
# Replace rather than overwrite: writing into a running signed binary crashes it.
rm -f "$app/Contents/MacOS/quickcrop"
if [ "${QUICKCROP_UNIVERSAL:-0}" = 1 ]; then
    lipo -create target/aarch64-apple-darwin/compact/quickcrop target/x86_64-apple-darwin/compact/quickcrop -output "$app/Contents/MacOS/quickcrop"
else
    cp target/compact/quickcrop "$app/Contents/MacOS/quickcrop"
fi
if [ -n "${QUICKCROP_VERSION:-}" ]; then
    for field in CFBundleShortVersionString CFBundleVersion; do
        plutil -replace "$field" -string "$QUICKCROP_VERSION" "$app/Contents/Info.plist"
    done
fi
codesign --force --sign "$identity" "$app"
codesign --verify --strict "$app"
touch "$app" # Finder caches icons by modification time
du -sh "$app"
