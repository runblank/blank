#!/usr/bin/env bash
# Turn a built blank program into Blank.app, its disk image and its update zip.

set -euo pipefail

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo_root="$(cd "$script_dir/../.." && pwd)"
notice="$repo_root/NOTICE.md"
icon_license="$repo_root/crates/blank_ui/assets/icons/LICENSE-lucide.txt"
template="$script_dir/Info.plist.template"
entitlements="$script_dir/Blank.entitlements"
icon_source="$repo_root/crates/blank/assets/brand/icon_512x512.png"

fail() {
	printf 'Packaging the Mac app: %s\n' "$*" >&2
	exit 1
}

usage() {
	echo "Usage: packaging/macos/package.sh --binary <blank> --version <version> --out <folder> --voice <file>" >&2
	echo "    [--sign <signing identity>]" >&2
	echo "    [--notary-key <.p8 file> --notary-key-id <id> --notary-issuer <id>]" >&2
}

binary=""
version=""
out=""
voice=""
identity=""
notary_key=""
notary_key_id=""
notary_issuer=""

while [ "$#" -gt 0 ]; do
	case "$1" in
		--binary | --version | --out | --voice | --sign | --notary-key | --notary-key-id | --notary-issuer)
			[ "$#" -ge 2 ] && [ -n "$2" ] || fail "Missing value for $1."
			case "$1" in
				--binary) binary="$2" ;;
				--version) version="$2" ;;
				--out) out="$2" ;;
				--voice) voice="$2" ;;
				--sign) identity="$2" ;;
				--notary-key) notary_key="$2" ;;
				--notary-key-id) notary_key_id="$2" ;;
				--notary-issuer) notary_issuer="$2" ;;
			esac
			shift 2
			;;
		-h | --help)
			usage
			exit 0
			;;
		*) fail "Unknown argument: $1" ;;
	esac
done

[ -n "$binary" ] || fail "Missing --binary."
[ -n "$version" ] || fail "Missing --version."
[ -n "$out" ] || fail "Missing --out."
[ -n "$voice" ] || fail "Missing --voice."
case "$version" in
	*/* | *$'\n'*) fail "The version may not contain a slash or a line break." ;;
esac

[ -f "$binary" ] || fail "The program does not exist: $binary"
[ -r "$binary" ] || fail "The program cannot be read: $binary"
[ -f "$voice" ] || fail "The voice pack does not exist: $voice"
[ -r "$voice" ] || fail "The voice pack cannot be read: $voice"
description="$(file -b "$binary" 2>/dev/null || true)"
case "$description" in
	*Mach-O*executable*) ;;
	*) fail "The program is not a Mac program: $binary" ;;
esac

[ -f "$template" ] || fail "The Info.plist template is missing: $template"
[ -f "$entitlements" ] || fail "The entitlements file is missing: $entitlements"
[ -f "$icon_source" ] || fail "The app icon is missing: $icon_source"
[ -f "$notice" ] || fail "The notice file is missing: $notice"
[ -f "$icon_license" ] || fail "The Lucide licence is missing: $icon_license"

notary_values=0
[ -n "$notary_key" ] && notary_values=$((notary_values + 1))
[ -n "$notary_key_id" ] && notary_values=$((notary_values + 1))
[ -n "$notary_issuer" ] && notary_values=$((notary_values + 1))
if [ "$notary_values" -ne 0 ] && [ "$notary_values" -ne 3 ]; then
	fail "The notary key, key id and issuer must be given together."
fi
if [ -n "$notary_key" ] && [ -z "$identity" ]; then
	fail "The notary values can only be used with --sign."
fi
if [ -n "$notary_key" ] && [ ! -f "$notary_key" ]; then
	fail "The notary key does not exist: $notary_key"
fi

if [ -e "$out" ] && [ ! -d "$out" ]; then
	fail "The output path is not a folder: $out"
fi

out_existed=0
[ -d "$out" ] && out_existed=1
mkdir -p "$out" || fail "Could not make the output folder: $out"
work="$(mktemp -d "$out/.blank-package.XXXXXX")" || fail "Could not make a work folder in $out."

cleanup() {
	local status=$?
	if [ -n "${work:-}" ] && [ -d "$work" ]; then
		rm -rf "$work"
	fi
	if [ "$status" -ne 0 ] && [ "$out_existed" -eq 0 ] && [ -d "${out:-}" ]; then
		rmdir "$out" 2>/dev/null || true
	fi
}
trap cleanup EXIT
trap 'exit 1' INT TERM HUP

app="$work/Blank.app"
dmg_name="Blank-${version}-mac.dmg"
zip_name="Blank-${version}-mac.zip"
dmg="$work/$dmg_name"
zip="$work/$zip_name"

mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
while IFS= read -r line || [ -n "$line" ]; do
	printf '%s\n' "${line//@VERSION@/$version}"
done <"$template" >"$app/Contents/Info.plist" || fail "Could not make Info.plist."
cp -p "$binary" "$app/Contents/MacOS/blank" || fail "Could not copy the program into the app."
if [ ! -x "$app/Contents/MacOS/blank" ]; then
	chmod +x "$app/Contents/MacOS/blank" || fail "Could not make the program runnable."
fi

iconset="$work/Blank.iconset"
mkdir -p "$iconset"
make_icon() {
	sips -z "$1" "$1" "$icon_source" --out "$iconset/$2" >/dev/null 2>&1 || fail "Could not make the icon size $1."
}
make_icon 16 icon_16x16.png
make_icon 32 icon_16x16@2x.png
make_icon 32 icon_32x32.png
make_icon 64 icon_32x32@2x.png
make_icon 128 icon_128x128.png
make_icon 256 icon_128x128@2x.png
make_icon 256 icon_256x256.png
make_icon 512 icon_256x256@2x.png
make_icon 512 icon_512x512.png
iconutil -c icns "$iconset" -o "$app/Contents/Resources/icon.icns" || fail "Could not make the app icon."
mkdir -p "$app/Contents/Resources/voice" || fail "Could not make the voice folder."
cp -p "$voice" "$app/Contents/Resources/voice/$(basename "$voice")" || fail "Could not copy the voice pack."
cp -p "$notice" "$app/Contents/Resources/NOTICE.md" || fail "Could not copy the notice file."
cp -p "$icon_license" "$app/Contents/Resources/LICENSE-lucide.txt" || fail "Could not copy the Lucide licence."

if [ -n "$identity" ]; then
	codesign --force --sign "$identity" --options runtime --entitlements "$entitlements" --timestamp "$app" || fail "Could not sign the app."
else
	codesign --force --sign - "$app" || fail "Could not sign the app."
fi

notarize_and_staple() {
	local target="$1" kind="$2" upload
	if [ -z "$notary_key" ]; then
		return 0
	fi
	if [ "$target" = "$app" ]; then
		upload="$work/notary-app.zip"
		ditto -c -k --sequesterRsrc --keepParent "$app" "$upload" || fail "Could not make the app archive for Apple's check."
	else
		upload="$target"
	fi
	xcrun notarytool submit "$upload" --key "$notary_key" --key-id "$notary_key_id" --issuer "$notary_issuer" --wait || fail "Apple did not accept the $kind."
	xcrun stapler staple "$target" || fail "Could not staple Apple's answer to the $kind."
	xcrun stapler validate "$target" || fail "Could not validate Apple's answer on the $kind."
}

notarize_and_staple "$app" app

dmg_source="$work/dmg"
mkdir -p "$dmg_source"
ditto "$app" "$dmg_source/Blank.app" || fail "Could not prepare the disk image."
ln -s /Applications "$dmg_source/Applications" || fail "Could not prepare the disk image."
hdiutil create -quiet -volname "Blank" -srcfolder "$dmg_source" -ov -format UDZO "$dmg" || fail "Could not make the disk image."

if [ -n "$identity" ]; then
	codesign --force --sign "$identity" --timestamp "$dmg" || fail "Could not sign the disk image."
else
	codesign --force --sign - "$dmg" || fail "Could not sign the disk image."
fi

notarize_and_staple "$dmg" "disk image"

ditto -c -k --sequesterRsrc --keepParent "$app" "$zip" || fail "Could not make the update zip."

rm -rf "$out/Blank.app" "$out/$dmg_name" "$out/$zip_name" || fail "Could not clear the old downloads in $out."
mv "$app" "$out/Blank.app" || fail "Could not put the app in $out."
mv "$dmg" "$out/$dmg_name" || fail "Could not put the disk image in $out."
mv "$zip" "$out/$zip_name" || fail "Could not put the update zip in $out."
