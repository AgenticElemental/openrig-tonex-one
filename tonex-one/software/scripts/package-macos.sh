#!/bin/sh
# Builds the macOS app for OpenRig for ToneX One and packages it next to the Windows builds:
#   dist/OpenRig-for-ToneX-One-v<version>-macOS.dmg   (for people: drag to Applications)
#   dist/OpenRig-for-ToneX-One-v<version>-macOS.zip   (for the in-app updater)
#   plus a .sha256 for each.
# One universal binary (Apple Silicon + Intel), macOS 11+. Runs on a Mac (or a macOS CI runner).
#
# Signing: ad-hoc by default (free; first launch needs "Open Anyway"). With these set it signs
# with a Developer ID, hardened runtime, and notarizes + staples:
#   MACOS_SIGN_IDENTITY   "Developer ID Application: Name (TEAMID)" (in the default keychain)
#   APPLE_ID, APPLE_TEAM_ID, APPLE_APP_PASSWORD   (app-specific password for notarytool)
# TONE3000_PUBLISHABLE_KEY (or a tone3000.key file) bakes in the TONE3000 key, as on Windows.
#
# Usage:
#   sh scripts/package-macos.sh
#   sh scripts/package-macos.sh --build-only <aarch64-apple-darwin|x86_64-apple-darwin>
#   sh scripts/package-macos.sh --package-from <arm64_bin> <x86_64_bin>

set -eu

mode=all
build_target=""
arm64_bin=""
x86_64_bin=""
case "${1:-}" in
    "")
        ;;
    --build-only)
        [ "$#" -eq 2 ] || { echo "Usage: $0 --build-only <target>" >&2; exit 2; }
        mode=build_only
        build_target="$2"
        case "$build_target" in
            aarch64-apple-darwin|x86_64-apple-darwin) ;;
            *) echo "Unsupported target: $build_target" >&2; exit 2 ;;
        esac
        ;;
    --package-from)
        [ "$#" -eq 3 ] || { echo "Usage: $0 --package-from <arm64_bin> <x86_64_bin>" >&2; exit 2; }
        mode=package_from
        caller_pwd=$(pwd)
        case "$2" in
            /*) arm64_bin="$2" ;;
            *) arm64_bin="$caller_pwd/$2" ;;
        esac
        case "$3" in
            /*) x86_64_bin="$3" ;;
            *) x86_64_bin="$caller_pwd/$3" ;;
        esac
        ;;
    *)
        echo "Unknown option: $1" >&2
        exit 2
        ;;
esac

root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
# Workspace root holding core/ and tonex-one/ (same layout in the public mirror).
workspace=$(cd "$root/../.." && pwd)
. "$workspace/core/packaging/release-hygiene.sh"

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | tr -d '\r' | head -n 1)
[ -n "$version" ] || { echo "No workspace version in Cargo.toml" >&2; exit 1; }
build=$(git rev-list --count HEAD 2>/dev/null || echo 1)

if [ -z "${TONE3000_PUBLISHABLE_KEY:-}" ] && [ -f tone3000.key ]; then
    TONE3000_PUBLISHABLE_KEY=$(tr -d ' \r\n' < tone3000.key)
fi
if [ -n "${TONE3000_PUBLISHABLE_KEY:-}" ]; then
    case "$TONE3000_PUBLISHABLE_KEY" in
        t3k_pub_*) export TONE3000_PUBLISHABLE_KEY ;;
        *) echo "TONE3000 key must be the publishable key (t3k_pub_...)" >&2; exit 1 ;;
    esac
else
    echo "No TONE3000 key: the app will ask for a TONE3000 publishable key if used"
fi

product="OpenRig for ToneX One"
stem="OpenRig-for-ToneX-One-v$version-macOS"
exe=tonex-one-software   # the executable inside the .app (Info.plist CFBundleExecutable)
bin=openrig-tonex-one     # what cargo builds (#71)
export MACOSX_DEPLOYMENT_TARGET=11.0

build_one() {
    release_path_remap "$workspace"
    rustup target add "$1" >/dev/null
    # Third-party build scripts and proc macros run during the build: never let them see the
    # signing and notarization secrets (only the publishable TONE3000 key is compiled in).
    env -u MACOS_SIGN_IDENTITY -u APPLE_ID -u APPLE_TEAM_ID -u APPLE_APP_PASSWORD \
        -u MACOS_CERT_P12_BASE64 -u MACOS_CERT_PASSWORD \
        cargo build --release --locked -p tonex-one-software --target "$1"
}

if [ "$mode" = build_only ]; then
    build_one "$build_target"
    exit 0
fi

if [ "$mode" = all ]; then
    for target in aarch64-apple-darwin x86_64-apple-darwin; do
        build_one "$target"
    done
    arm64_bin="target/aarch64-apple-darwin/release/$bin"
    x86_64_bin="target/x86_64-apple-darwin/release/$bin"
else
    [ -f "$arm64_bin" ] || { echo "Missing arm64 binary: $arm64_bin" >&2; exit 1; }
    [ -f "$x86_64_bin" ] || { echo "Missing x86_64 binary: $x86_64_bin" >&2; exit 1; }
fi

work="target/macos-package"
app="$work/$product.app"
rm -rf "$work"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"

lipo -create -output "$app/Contents/MacOS/$exe" \
    "$arm64_bin" \
    "$x86_64_bin"
chmod +x "$app/Contents/MacOS/$exe"
assert_no_local_paths "$workspace" "$app/Contents/MacOS/$exe"

# Guard against issue #5: empty client_id when a key was supposed to be baked in.
if [ -n "${TONE3000_PUBLISHABLE_KEY:-}" ]; then
    for slice in "$arm64_bin" "$x86_64_bin"; do
        if ! grep -a -F -q "$TONE3000_PUBLISHABLE_KEY" "$slice"; then
            echo "Packaged slice $slice is missing baked TONE3000 key (TONE3000_PUBLISHABLE_KEY was set). Refusing to ship a blank client_id build." >&2
            exit 1
        fi
    done
    echo "TONE3000 publishable key present in both arch slices"
fi

sed -e "s/@VERSION@/$version/" -e "s/@BUILD@/$build/" packaging/macos/Info.plist.in > "$app/Contents/Info.plist"
plutil -lint "$app/Contents/Info.plist" >/dev/null
printf 'APPL????' > "$app/Contents/PkgInfo"

# App icon from the same artwork as the Windows icon.
iconset="$work/AppIcon.iconset"
mkdir -p "$iconset"
src=assets/logo/icon_src.jpg
for size in 16 32 128 256 512; do
    sips -s format png -z "$size" "$size" "$src" --out "$iconset/icon_${size}x${size}.png" >/dev/null
    double=$((size * 2))
    sips -s format png -z "$double" "$double" "$src" --out "$iconset/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$iconset" -o "$app/Contents/Resources/AppIcon.icns"

notarize() {
    # $1: file to submit (zip or dmg)
    xcrun notarytool submit "$1" --apple-id "$APPLE_ID" --team-id "$APPLE_TEAM_ID" \
        --password "$APPLE_APP_PASSWORD" --wait
}

if [ -n "${MACOS_SIGN_IDENTITY:-}" ]; then
    codesign --force --timestamp --options runtime \
        --entitlements packaging/macos/entitlements.plist \
        --sign "$MACOS_SIGN_IDENTITY" "$app"
else
    codesign --force --sign - "$app"
fi
codesign --verify --strict --verbose=2 "$app"

mkdir -p dist
zip="dist/$stem.zip"
dmg="dist/$stem.dmg"
rm -f "$zip" "$dmg"
ditto -c -k --sequesterRsrc --keepParent "$app" "$zip"

if [ -n "${MACOS_SIGN_IDENTITY:-}" ] && [ -n "${APPLE_ID:-}" ]; then
    notarize "$zip"
    xcrun stapler staple "$app"
    rm -f "$zip"
    ditto -c -k --sequesterRsrc --keepParent "$app" "$zip"
fi

# Disk image: the app, an Applications shortcut to drag it onto, and the first-launch notes.
dmgroot="$work/dmg"
mkdir -p "$dmgroot"
cp -R "$app" "$dmgroot/"
ln -s /Applications "$dmgroot/Applications"
cp "packaging/macos/Read Me First.txt" "$dmgroot/"
hdiutil create -volname "$product" -srcfolder "$dmgroot" -ov -format UDZO "$dmg" >/dev/null
if [ -n "${MACOS_SIGN_IDENTITY:-}" ]; then
    codesign --force --timestamp --sign "$MACOS_SIGN_IDENTITY" "$dmg"
    if [ -n "${APPLE_ID:-}" ]; then
        notarize "$dmg"
        xcrun stapler staple "$dmg"
    fi
fi

for f in "$zip" "$dmg"; do
    (cd dist && shasum -a 256 "$(basename "$f")" > "$(basename "$f").sha256")
    echo "Built $f ($(cut -c1-12 < "$f.sha256")…)"
done
lipo -info "$app/Contents/MacOS/$exe"
