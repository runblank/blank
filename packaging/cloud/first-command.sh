#!/usr/bin/env bash
# Start the set-up of a Blank machine from the one command given on a bare host.
set -euo pipefail
umask 077

fail() {
  printf '%s\n' "$*" >&2
  exit 1
}

[ "$(id -u)" = 0 ] || fail "This command must run as root."
[ -n "${PACKAGE_URL:-}" ] || fail "The package address is missing."
[ -n "${PACKAGE_SHA256:-}" ] || fail "The package SHA-256 is missing."
case "$PACKAGE_URL" in
  https://*) ;;
  http://127.0.0.1:* | http://127.0.0.1/*) ;;
  *) fail "The package address must use https." ;;
esac
case "$PACKAGE_SHA256" in
  *[!0-9a-fA-F]* | '') fail "The package SHA-256 is not valid." ;;
esac
[ "${#PACKAGE_SHA256}" = 64 ] || fail "The package SHA-256 is not valid."

input="$(cat)"
[ -n "$input" ] || fail "The input is not valid JSON."
printf '%s' "$input" | python3 - <<'PY' || exit 1
import json
import re
import sys


def stop(message):
    sys.stderr.write(message + "\n")
    raise SystemExit(1)


raw = sys.stdin.buffer.read()
try:
    data = json.loads(raw.decode("utf-8"))
except Exception:
    stop("The input is not valid JSON.")
if not isinstance(data, dict):
    stop("The input is not a JSON object.")
expected = {"settings", "secret", "time_zone", "restore"}
if set(data.keys()) != expected:
    if expected - set(data.keys()):
        stop("The input is missing a field.")
    stop("The input has an unknown field.")
if not isinstance(data["settings"], dict):
    stop("The settings are not a JSON object.")
secret = data["secret"]
if type(secret) is not str or not secret:
    stop("The secret is not valid.")
if any(c in secret for c in "\r\n\0") or any(ord(c) < 32 or ord(c) == 127 for c in secret):
    stop("The secret is not valid.")
time_zone = data["time_zone"]
if type(time_zone) is not str or not time_zone or len(time_zone) > 64:
    stop("The time zone is not valid.")
if not re.match(r"^[A-Za-z0-9_+-]+(/[A-Za-z0-9_+-]+)*$", time_zone):
    stop("The time zone is not valid.")
if type(data["restore"]) is not bool:
    stop("The restore field is not true or false.")
PY

request=/etc/blank/set-up
mkdir -p /etc/blank
mkdir -p "$request"
chmod 0700 "$request"
printf '%s' "$input" > "$request/input.json.tmp"
chmod 0600 "$request/input.json.tmp"
mv -f "$request/input.json.tmp" "$request/input.json"
printf '%s' "$PACKAGE_URL" > "$request/url.tmp"
chmod 0600 "$request/url.tmp"
mv -f "$request/url.tmp" "$request/url"
printf '%s' "$PACKAGE_SHA256" > "$request/sha256.tmp"
chmod 0600 "$request/sha256.tmp"
mv -f "$request/sha256.tmp" "$request/sha256"
