#!/usr/bin/env bash
# Put the speech language packs on the voice release, one at a time.
set -euo pipefail

release=voice
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo="$(cd "$here/.." && pwd)"
packs="$repo/crates/blank_speech/packs.json"
base="https://huggingface.co/TelegramMessenger/TinyASR/resolve/0b8ad96c026b90e3d47e20fa2b3d7b0c87a68239/models"

sha256_of() {
	if command -v sha256sum >/dev/null 2>&1; then
		sha256sum "$1" | awk '{ print $1 }'
	else
		shasum -a 256 "$1" | awk '{ print $1 }'
	fi
}

[ -f "$packs" ] || {
	echo "The list of language packs is missing: $packs" >&2
	exit 1
}
list="$(
	python3 - "$packs" <<'PY'
import json
import sys

with open(sys.argv[1], encoding="utf-8") as source:
    data = json.load(source)
for pack in data["packs"]:
    name = pack["file"]
    size = pack["size"]
    sha = pack["sha256"]
    if not isinstance(name, str) or not name or "/" in name or "\\" in name or name.startswith("."):
        raise SystemExit(f"bad pack file name: {name!r}")
    if type(size) is not int or size <= 0:
        raise SystemExit(f"bad size for {name}: {size!r}")
    if not isinstance(sha, str) or len(sha) != 64:
        raise SystemExit(f"bad sha256 for {name}: {sha!r}")
    print(f"{name}\t{size}\t{sha}")
PY
)"
[ -n "$list" ] || {
	echo "No language packs are listed in $packs." >&2
	exit 1
}

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

if ! gh release view "$release" >/dev/null 2>&1; then
	gh release create "$release" \
		--title "Voice" \
		--latest=false \
		--notes "Speech language packs Blank downloads on first use."
fi
cp "$repo/editors/LICENSE-APACHE" "$work/LICENSE-TinyASR"
gh release upload "$release" "$work/LICENSE-TinyASR" "$repo/NOTICE.md" --clobber

while IFS=$'\t' read -r file size sha; do
	path="$work/$file"
	curl --fail --location --silent --show-error --retry 3 --output "$path" "$base/$file"
	got="$(wc -c <"$path" | tr -d ' ')"
	[ "$got" = "$size" ] || {
		echo "Wrong size for $file: got $got bytes, expected $size." >&2
		exit 1
	}
	actual="$(sha256_of "$path")"
	[ "$actual" = "$sha" ] || {
		echo "Wrong SHA-256 for $file: got $actual, expected $sha." >&2
		exit 1
	}
	gh release upload "$release" "$path" --clobber
	rm -f "$path"
done <<<"$list"
