#!/bin/bash
# Turn a CI-built app ZIP from this run into stapled, independently verified
# signed ZIP and DMG downloads.
set -euo pipefail
umask 077
input=$1
app_name=$2
bundle_id=$3
zip_output=$4
dmg_output=$5
shift 5
mkdir -p "$(dirname "$zip_output")" "$(dirname "$dmg_output")"
script_dir="$(cd "$(dirname "$0")" && pwd)"
work=$(mktemp -d "${RUNNER_TEMP:-/tmp}/notarize.XXXXXXXX")
keychain="$work/signing.keychain-db"
rw_mount="$work/rw-mount"
dmg_mount="$work/dmg-mount"
cleanup() {
    for mnt in "$rw_mount" "$dmg_mount"; do
        if [[ -d "$mnt" ]]; then
            hdiutil detach "$mnt" -quiet >/dev/null 2>&1 || hdiutil detach "$mnt" -force -quiet >/dev/null 2>&1 || true
        fi
    done
    security delete-keychain "$keychain" >/dev/null 2>&1 || true
    rm -rf "$work"
}
trap cleanup EXIT

ditto -x -k "$input" "$work/input"
app="$work/input/$app_name.app"
plist="$app/Contents/Info.plist"
test "$(plutil -extract CFBundleIdentifier raw "$plist")" = "$bundle_id"
executable=$(plutil -extract CFBundleExecutable raw "$plist")
actual_archs=$(lipo -archs "$app/Contents/MacOS/$executable" | xargs -n1 | LC_ALL=C sort)
expected_archs=$(printf '%s\n' "$@" | LC_ALL=C sort)
if [[ "$actual_archs" != "$expected_archs" ]]; then
    echo "Unexpected architectures in $app_name: $actual_archs" >&2
    exit 1
fi

keychain_password=$(openssl rand -hex 32)
security create-keychain -p "$keychain_password" "$keychain"
security set-keychain-settings -lut 3600 "$keychain"
security unlock-keychain -p "$keychain_password" "$keychain"
printf '%s' "${MAC_CERTIFICATE_P12:?}" | base64 -D > "$work/identity.p12"
security import "$work/identity.p12" -k "$keychain" -P "${MAC_CERTIFICATE_PASSWORD:?}" -T /usr/bin/codesign
rm "$work/identity.p12"
security import "$(dirname "$0")/developer-id-g2.pem" -k "$keychain"
security set-key-partition-list -S apple-tool:,apple: -s -k "$keychain_password" "$keychain" >/dev/null
security list-keychains -d user -s "$keychain" "$HOME/Library/Keychains/login.keychain-db"
identity=$(security find-identity -v -p codesigning "$keychain" |
    awk -v team="(${MAC_TEAM_ID:?})\"" '/"Developer ID Application: / && index($0, team) {print $2}')
[[ "$identity" =~ ^[0-9A-Fa-f]{40}$ ]] || { echo 'Expected exactly one Developer ID Application identity for this team.' >&2; exit 1; }

xcrun notarytool store-credentials signing --keychain "$keychain" \
    --apple-id "${MAC_NOTARY_APPLE_ID:?}" --team-id "$MAC_TEAM_ID" --password "${MAC_NOTARY_APP_PASSWORD:?}"
auth=(--keychain-profile signing --keychain "$keychain")

notarize_and_check() {
    local artifact=$1
    local label=$2
    local result_json=$3
    xcrun notarytool submit "$artifact" "${auth[@]}" --wait --timeout 30m --output-format json > "$result_json"
    local status submission
    status=$(plutil -extract status raw "$result_json")
    submission=$(plutil -extract id raw "$result_json")
    echo "Apple notarization ($label) $submission returned $status."
    if [[ "$status" != Accepted ]]; then
        xcrun notarytool log "$submission" "${auth[@]}"
        exit 1
    fi
}

# 1. Sign, notarize, staple, and verify the .app bundle (and produce signed ZIP).
codesign --force --options runtime --timestamp --sign "$identity" "$app"
codesign --verify --deep --strict "$app"
ditto -c -k --keepParent "$app" "$work/submit.zip"
notarize_and_check "$work/submit.zip" "app" "$work/app-result.json"
xcrun stapler staple "$app"
ditto -c -k --keepParent "$app" "$zip_output"
chmod 644 "$zip_output"
ditto -x -k "$zip_output" "$work/verify"
verified="$work/verify/$app_name.app"
codesign --verify --deep --strict "$verified"
xcrun stapler validate "$verified"
spctl --assess --type execute --verbose=2 "$verified"

# 2. Build a styled UDZO .dmg containing the stapled .app + /Applications symlink,
#    HiDPI Eclipse background, custom volume icon, and Finder .DS_Store layout,
#    then Developer ID sign, notarize, staple, and verify the .dmg itself.
dmg_stage="$work/dmg-stage"
mkdir -p "$dmg_stage/.background"
chmod 755 "$dmg_stage"
ditto "$app" "$dmg_stage/$app_name.app"
ln -s /Applications "$dmg_stage/Applications"

if [[ -f "$app/Contents/Resources/$app_name.icns" ]]; then
    cp "$app/Contents/Resources/$app_name.icns" "$dmg_stage/.VolumeIcon.icns"
fi

# Combine 1x (660x400) and @2x (1320x800) PNGs into an Apple HiDPI multi-rep TIFF
# so Finder renders at 660x400 logical points on both standard and Retina displays.
bg_1x="$script_dir/dmg-background.png"
bg_2x="$script_dir/dmg-background@2x.png"
/usr/bin/tiffutil -cathidpicheck "$bg_1x" "$bg_2x" -out "$dmg_stage/.background/background.tiff"

stage_mb=$(du -sm "$dmg_stage" | awk '{print $1}')
rw_size_mb=$((stage_mb + 32))
rw_dmg="$work/$app_name-rw.dmg"
raw_dmg="$work/$app_name.dmg"

for attempt in 1 2 3; do
    rm -f "$rw_dmg"
    if hdiutil create -volname "$app_name" -srcfolder "$dmg_stage" -size "${rw_size_mb}m" -ov -format UDRW -fs HFS+ "$rw_dmg"; then
        break
    fi
    if [[ "$attempt" -eq 3 ]]; then
        echo "hdiutil create (UDRW) failed after 3 attempts" >&2
        exit 1
    fi
    sleep 5
done

mkdir -p "$rw_mount"
hdiutil attach "$rw_dmg" -nobrowse -readwrite -mountpoint "$rw_mount"
chflags hidden "$rw_mount/.background" || true
if [[ -f "$rw_mount/.VolumeIcon.icns" ]] && command -v SetFile >/dev/null 2>&1; then
    SetFile -a C "$rw_mount"
    chflags hidden "$rw_mount/.VolumeIcon.icns" || true
fi

# Write Finder .DS_Store headlessly (no Finder GUI / AppleScript needed on CI).
py_bin="python3"
if ! "$py_bin" -c "import ds_store, mac_alias" >/dev/null 2>&1; then
    python3 -m venv "$work/pyvenv"
    "$work/pyvenv/bin/pip" install --quiet --disable-pip-version-check ds-store mac-alias
    py_bin="$work/pyvenv/bin/python"
fi
"$py_bin" "$script_dir/configure_dmg.py" "$rw_mount" "$app_name" ".background/background.tiff"
sync

for attempt in 1 2 3; do
    if hdiutil detach "$rw_mount" -quiet; then
        break
    fi
    if [[ "$attempt" -eq 3 ]]; then
        hdiutil detach "$rw_mount" -force -quiet
    else
        sleep 3
    fi
done

for attempt in 1 2 3; do
    rm -f "$raw_dmg"
    if hdiutil convert "$rw_dmg" -format UDZO -imagekey zlib-level=9 -o "$raw_dmg"; then
        break
    fi
    if [[ "$attempt" -eq 3 ]]; then
        echo "hdiutil convert (UDZO) failed after 3 attempts" >&2
        exit 1
    fi
    sleep 5
done
rm -f "$rw_dmg"

codesign --force --timestamp --sign "$identity" "$raw_dmg"
codesign --verify --verbose=2 "$raw_dmg"
notarize_and_check "$raw_dmg" "dmg" "$work/dmg-result.json"
xcrun stapler staple "$raw_dmg"
cp "$raw_dmg" "$dmg_output"
chmod 644 "$dmg_output"

codesign --verify --verbose=2 "$dmg_output"
xcrun stapler validate "$dmg_output"
spctl --assess --type open --context context:primary-signature --verbose=2 "$dmg_output"

# Mount the finalized DMG and confirm layout metadata and nested .app Gatekeeper status.
mkdir -p "$dmg_mount"
hdiutil attach "$dmg_output" -nobrowse -readonly -mountpoint "$dmg_mount"
test -f "$dmg_mount/.DS_Store"
test -f "$dmg_mount/.background/background.tiff"
codesign --verify --deep --strict "$dmg_mount/$app_name.app"
xcrun stapler validate "$dmg_mount/$app_name.app"
spctl --assess --type execute --verbose=2 "$dmg_mount/$app_name.app"
hdiutil detach "$dmg_mount" -quiet
