#!/bin/sh
# Build dist/QuickCrop.app.
#
# macOS ties the Screen Recording permission to the signing certificate, so the
# app is signed with the "QuickCrop" certificate when the keychain has it
# (override with QUICKCROP_SIGN_IDENTITY). An ad hoc signature works too, but
# then the permission is lost on every build.
set -eu
cd "$(dirname "$0")/.."
cargo build --locked --profile compact --no-default-features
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
cp target/compact/quickcrop "$app/Contents/MacOS/quickcrop"
codesign --force --sign "$identity" "$app"
codesign --verify --strict "$app"
touch "$app" # Finder caches icons by modification time
du -sh "$app"
