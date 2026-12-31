#!/usr/bin/env bash
# Make the Mac downloads, write and sign the updates list, or publish a Blank release.
set -euo pipefail

repo="runblank/blank"
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$(cd "$here/.." && pwd)"
fail() {
  printf 'Releasing Blank: %s\n' "$*" >&2
  exit 1
}
usage() {
  printf '%s\n' 'Usage:' \
    '  packaging/release.sh mac <version> --sign "<signing identity>" --notary-key <.p8 file> --notary-key-id <id> --notary-issuer <id>' \
    '  packaging/release.sh list <version> --key <private key file> --out <folder>' \
    '  packaging/release.sh publish <version> --list <folder>' >&2
}
need_value() {
  [ "$#" -ge 2 ] && [ -n "$2" ] || fail "Missing a value for $1."
}
require_gh() {
  command -v gh >/dev/null 2>&1 || fail "The GitHub program gh is not installed."
}
cleanup_work() {
  local status=$?
  if [ -n "${work:-}" ] && [ -d "$work" ]; then
    rm -rf "$work"
  fi
  return "$status"
}
release_mac() {
  require_gh
  command -v lipo >/dev/null 2>&1 || fail "The lipo program is needed to check the Mac program, and it is not on this computer."
  local tag="v$version" is_draft work binary archs lowest target
  local has_arm64=0 has_x86_64=0 arch dmg zip
  local -a arch_list=()
  command -v cargo >/dev/null 2>&1 || fail "The cargo program is needed to build Blank, and it is not on this computer."
  if ! gh release view "$tag" --repo "$repo" --json isDraft >/dev/null 2>&1; then
    fail "There is no draft release for tag $tag."
  fi
  is_draft="$(gh release view "$tag" --repo "$repo" --json isDraft --jq '.isDraft')" ||
    fail "Could not read the release for tag $tag."
  [ "$is_draft" = "true" ] || fail "The release for tag $tag is not a draft."
  work="$(mktemp -d)" || fail "Could not make a work folder."
  trap cleanup_work EXIT
  mkdir -p "$work/out"
  lowest="$(plutil -extract LSMinimumSystemVersion raw "$here/macos/Info.plist.template")" ||
    fail "Could not read the lowest macOS from the Info.plist template."
  for target in aarch64-apple-darwin x86_64-apple-darwin; do
    (cd "$root" && MACOSX_DEPLOYMENT_TARGET="$lowest" CARGO_INCREMENTAL=0 \
      cargo build --release --locked -p blank --target "$target") ||
      fail "Could not build Blank for $target. If the target is missing, add it with: rustup target add $target"
  done
  binary="$work/blank-mac"
  lipo -create "$root/target/aarch64-apple-darwin/release/blank" "$root/target/x86_64-apple-darwin/release/blank" \
    -output "$binary" || fail "Could not join the two Mac programs into one."
  archs="$(lipo -archs "$binary" 2>/dev/null || true)"
  read -r -a arch_list <<<"$archs"
  for arch in "${arch_list[@]}"; do
    case "$arch" in
      arm64 | aarch64) has_arm64=1 ;;
      x86_64) has_x86_64=1 ;;
    esac
  done
  if [ "$has_arm64" -ne 1 ] || [ "$has_x86_64" -ne 1 ]; then
    fail "The built program is not for both Mac chips (lipo found: ${archs:-none})."
  fi
  mkdir -p "$work/voice"
  bash "$here/voice_pack.sh" "$work/voice" || fail "Could not fetch the English speech pack."
  bash "$here/macos/package.sh" --binary "$binary" --version "$version" --out "$work/out" \
    --voice "$work/voice/en-ru-uk.tzf" \
    --sign "$identity" --notary-key "$notary_key" --notary-key-id "$notary_key_id" --notary-issuer "$notary_issuer"
  dmg="$work/out/Blank-$version-mac.dmg"
  zip="$work/out/Blank-$version-mac.zip"
  [ -f "$dmg" ] && [ -f "$zip" ] || fail "The Mac packaging did not make the disk image and update zip."
  gh release upload "$tag" "$dmg" "$zip" --repo "$repo" --clobber ||
    fail "Could not put the Mac files on the draft release for tag $tag."
  echo "Put Blank-$version-mac.dmg and Blank-$version-mac.zip on the draft release for tag $tag."
}
release_list() {
  require_gh
  local tag="v$version" openssl work files list
  if [ -x /opt/homebrew/opt/openssl@3/bin/openssl ]; then
    openssl=/opt/homebrew/opt/openssl@3/bin/openssl
  elif command -v openssl >/dev/null 2>&1; then
    openssl="$(command -v openssl)"
  else
    fail "No OpenSSL program was found. Install OpenSSL 3 so the updates list can be signed with Ed25519."
  fi
  if ! gh release view "$tag" --repo "$repo" --json isDraft >/dev/null 2>&1; then
    fail "There is no release for tag $tag."
  fi
  work="$(mktemp -d)" || fail "Could not make a work folder."
  trap cleanup_work EXIT
  files="$work/files"
  mkdir -p "$files"
  gh release download "$tag" --repo "$repo" --dir "$files" --clobber ||
    fail "Could not download the files on the release for tag $tag."
  python3 "$root/packaging/updates_list.py" --version "$version" --files "$files" --out "$out"
  list="$out/updates.json"
  [ -f "$list" ] || fail "No updates list was written to $list."
  "$openssl" pkeyutl -sign -rawin -inkey "$key" -in "$list" -out "$work/signature.bin" ||
    fail "Could not sign the updates list with $openssl. The key must be Ed25519 and OpenSSL 3 is needed."
  "$openssl" pkey -in "$key" -pubout -out "$work/public.pem" ||
    fail "Could not derive the public key from the key file: $key"
  base64 < "$work/signature.bin" | tr -d '[:space:]' > "$out/updates.json.sig"
  printf '\n' >> "$out/updates.json.sig"
  "$openssl" base64 -d -in "$out/updates.json.sig" -out "$work/decoded.bin" ||
    fail "Could not read back the signature in $out/updates.json.sig."
  "$openssl" pkeyutl -verify -rawin -pubin -inkey "$work/public.pem" -in "$list" -sigfile "$work/decoded.bin" >/dev/null ||
    fail "The updates list signature did not check against the public key from $key."
  echo "Wrote $out/updates.json and $out/updates.json.sig."
}
release_publish() {
  require_gh
  local tag="v$version" json="$list_dir/updates.json" sig="$list_dir/updates.json.sig" list_version
  [ -d "$list_dir" ] || fail "The updates list folder does not exist: $list_dir"
  [ -f "$json" ] || fail "The updates list file does not exist: $json"
  [ -f "$sig" ] || fail "The updates signature file does not exist: $sig"
  [ -r "$json" ] || fail "The updates list file cannot be read: $json"
  [ -r "$sig" ] || fail "The updates signature file cannot be read: $sig"
  list_version="$(python3 - "$json" <<'PY'
import json, sys
try:
    with open(sys.argv[1], encoding="utf-8") as file:
        value = json.load(file)["version"]
except Exception:
    raise SystemExit(1)
if not isinstance(value, str):
    raise SystemExit(1)
print(value)
PY
)" || fail "Could not read the version from $json."
  if [ "$list_version" != "$version" ]; then
    fail "The updates list is for version $list_version, not $version. Nothing was published."
  fi
  if ! gh release view "$tag" --repo "$repo" >/dev/null 2>&1; then
    fail "There is no release for tag $tag."
  fi
  gh release edit "$tag" --repo "$repo" --draft=false --prerelease=false --latest ||
    fail "Could not make the release for tag $tag public."
  if ! gh release view updates --repo "$repo" >/dev/null 2>&1; then
    gh release create updates --repo "$repo" --title "Updates" --latest=false --notes "Blank's updates list." ||
      fail "Could not make the updates release."
  fi
  gh release upload updates "$sig" --repo "$repo" --clobber ||
    fail "Could not put updates.json.sig on the updates release."
  gh release upload updates "$json" --repo "$repo" --clobber ||
    fail "Could not put updates.json on the updates release."
  echo "Published Blank $version and put the updates list on the updates release."
}
command="${1:-}"
version="${2:-}"
[ -n "$command" ] || { usage; exit 2; }
case "$command" in
  mac | list | publish) ;;
  *) usage; exit 2 ;;
esac
[ -n "$version" ] || fail "Missing the version."
case "$version" in */* | *$'\n'* | *$'\r'*) fail "The version may not contain a slash or a line break." ;; esac
shift 2
case "$command" in
  mac)
    identity="" notary_key="" notary_key_id="" notary_issuer=""
    while [ "$#" -gt 0 ]; do
      case "$1" in
        --sign | --notary-key | --notary-key-id | --notary-issuer)
          need_value "$@"
          case "$1" in
            --sign) identity="$2" ;;
            --notary-key) notary_key="$2" ;;
            --notary-key-id) notary_key_id="$2" ;;
            --notary-issuer) notary_issuer="$2" ;;
          esac
          shift 2
          ;;
        -h | --help) usage; exit 0 ;;
        *) fail "Unknown argument: $1" ;;
      esac
    done
    [ -n "$identity" ] || fail "Missing --sign."
    [ -n "$notary_key" ] || fail "Missing --notary-key."
    [ -n "$notary_key_id" ] || fail "Missing --notary-key-id."
    [ -n "$notary_issuer" ] || fail "Missing --notary-issuer."
    [ -f "$notary_key" ] || fail "The notary key file does not exist: $notary_key"
    [ -r "$notary_key" ] || fail "The notary key file cannot be read: $notary_key"
    release_mac
    ;;
  list)
    key="" out=""
    while [ "$#" -gt 0 ]; do
      case "$1" in
        --key | --out)
          need_value "$@"
          if [ "$1" = "--key" ]; then key="$2"; else out="$2"; fi
          shift 2
          ;;
        -h | --help) usage; exit 0 ;;
        *) fail "Unknown argument: $1" ;;
      esac
    done
    [ -n "$key" ] || fail "Missing --key."
    [ -n "$out" ] || fail "Missing --out."
    [ -f "$key" ] || fail "The private key file does not exist: $key"
    [ -r "$key" ] || fail "The private key file cannot be read: $key"
    if [ -e "$out" ] && [ ! -d "$out" ]; then fail "The output path is not a folder: $out"; fi
    release_list
    ;;
  publish)
    list_dir=""
    while [ "$#" -gt 0 ]; do
      case "$1" in
        --list)
          need_value "$@"
          list_dir="$2"
          shift 2
          ;;
        -h | --help) usage; exit 0 ;;
        *) fail "Unknown argument: $1" ;;
      esac
    done
    [ -n "$list_dir" ] || fail "Missing --list."
    release_publish
    ;;
esac
