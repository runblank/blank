# Shared details for the speech pack scripts: where packs come from and how they are checked.

base="https://huggingface.co/TelegramMessenger/TinyASR/resolve/0b8ad96c026b90e3d47e20fa2b3d7b0c87a68239/models"

sha256_of() {
	if command -v sha256sum >/dev/null 2>&1; then
		sha256sum "$1" | awk '{ print $1 }'
	else
		shasum -a 256 "$1" | awk '{ print $1 }'
	fi
}

# Print the size and SHA-256 of one pack file from packs.json, separated by a tab.
pack_details() {
	local packs="$1" file="$2" python
	if command -v python3 >/dev/null 2>&1; then
		python=python3
	elif command -v python >/dev/null 2>&1; then
		python=python
	else
		echo "Python 3 is needed to read $packs." >&2
		return 1
	fi
	# Python on Windows ends its lines with a carriage return.
	"$python" - "$packs" "$file" <<'PY' | tr -d '\r'
import json
import sys

with open(sys.argv[1], encoding="utf-8") as source:
    data = json.load(source)
for pack in data["packs"]:
    if pack["file"] == sys.argv[2]:
        name = pack["file"]
        size = pack["size"]
        sha = pack["sha256"]
        if type(size) is not int or size <= 0:
            raise SystemExit(f"bad size for {name}: {size!r}")
        if not isinstance(sha, str) or len(sha) != 64:
            raise SystemExit(f"bad sha256 for {name}: {sha!r}")
        print(f"{size}\t{sha}")
        break
else:
    raise SystemExit(f"{sys.argv[2]} is not listed in {sys.argv[1]}")
PY
}
