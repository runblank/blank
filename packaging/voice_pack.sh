#!/usr/bin/env bash
# Fetch, check and unpack the English speech pack into a folder.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo="$(cd "$here/.." && pwd)"
packs="$repo/crates/blank_speech/packs.json"
file="en-ru-uk.tzf.gz"
unpacked="en-ru-uk.tzf"

fail() {
	echo "Fetching the English speech pack: $*" >&2
	exit 1
}

if [ "$#" -ne 1 ] || [ -z "$1" ]; then
	echo "Usage: packaging/voice_pack.sh <folder>" >&2
	exit 2
fi
out="$1"

[ -f "$packs" ] || fail "the list of language packs is missing: $packs"
# shellcheck source=packaging/voice_lib.sh
. "$here/voice_lib.sh"
details="$(pack_details "$packs" "$file")" || fail "could not read $file from $packs"
IFS=$'\t' read -r size sha <<<"$details"

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
gz="$work/$file"
curl --fail --location --silent --show-error --retry 3 --output "$gz" "$base/$file" ||
	fail "could not download $file"
got="$(wc -c <"$gz" | tr -d ' ')"
[ "$got" = "$size" ] || fail "wrong size for $file: got $got bytes, expected $size"
actual="$(sha256_of "$gz")"
[ "$actual" = "$sha" ] || fail "wrong SHA-256 for $file: got $actual, expected $sha"
gzip -dc "$gz" >"$work/$unpacked" || fail "could not unpack $file"
mkdir -p "$out" || fail "could not make the folder $out"
mv -f "$work/$unpacked" "$out/$unpacked" || fail "could not put $unpacked in $out"
