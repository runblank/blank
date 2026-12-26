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
validation="$(cat <<'PY'
import json
import os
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
if secret is None:
    if not os.path.isfile("/etc/blank/machine-secret"):
        stop("This machine has no secret yet; the request must include one.")
elif type(secret) is not str or not secret:
    stop("The secret is not valid.")
elif any(c in secret for c in "\r\n\0") or any(ord(c) < 32 or ord(c) == 127 for c in secret):
    stop("The secret is not valid.")
time_zone = data["time_zone"]
if type(time_zone) is not str or not time_zone or len(time_zone) > 64:
    stop("The time zone is not valid.")
if not re.match(r"^[A-Za-z0-9_+-]+(/[A-Za-z0-9_+-]+)*$", time_zone):
    stop("The time zone is not valid.")
if type(data["restore"]) is not bool:
    stop("The restore field is not true or false.")
PY
)"
printf '%s' "$input" | python3 -c "$validation" || exit 1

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

runner_dir=/usr/local/lib/blank
runner=$runner_dir/blank-set-up-download
mkdir -p "$runner_dir"
chmod 0755 "$runner_dir"
cat > "$runner.tmp" <<'RUNNER_SCRIPT'
#!/usr/bin/env bash
# Download, check and run a machine's package until the set-up succeeds.
set -uo pipefail
umask 077

request=/etc/blank/set-up
input="$request/input.json"
url_file="$request/url"
sha_file="$request/sha256"
done_file=/var/lib/blank-set-up/set-up-done
lock=/run/blank-set-up.lock

log() {
  printf '%s\n' "$*"
}

acquire_lock() {
  if command -v flock >/dev/null 2>&1; then
    exec 9>"$lock"
    flock 9
    return
  fi
  while ! mkdir "$lock" 2>/dev/null; do
    sleep 1
  done
  trap 'rmdir "$lock" 2>/dev/null || true' EXIT INT TERM
}

hash_file() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | awk '{ print $1 }'
  else
    shasum -a 256 "$1" | awk '{ print $1 }'
  fi
}

request_digest() {
  [ -f "$input" ] && [ -f "$url_file" ] && [ -f "$sha_file" ] || return 1
  if command -v sha256sum >/dev/null 2>&1; then
    cat "$url_file" "$sha_file" "$input" | sha256sum | awk '{ print $1 }'
  else
    cat "$url_file" "$sha_file" "$input" | shasum -a 256 | awk '{ print $1 }'
  fi
}

run_once() {
  local url sha actual work pkg dir
  [ -f "$input" ] && [ -f "$url_file" ] && [ -f "$sha_file" ] || return 1
  url="$(cat "$url_file")"
  sha="$(cat "$sha_file")"
  case "$url" in
    https://*) ;;
    http://127.0.0.1:* | http://127.0.0.1/*) ;;
    *) log "The package address is not allowed."; return 1 ;;
  esac
  case "$sha" in
    *[!0-9a-fA-F]* | '') log "The package SHA-256 is not valid."; return 1 ;;
  esac
  [ "${#sha}" = 64 ] || { log "The package SHA-256 is not valid."; return 1; }
  mkdir -p /var/lib/blank-set-up
  chmod 0700 /var/lib/blank-set-up
  for old in /var/lib/blank-set-up/.set-up.*; do
    if [ -e "$old" ]; then
      rm -rf "$old"
    fi
  done
  work="$(mktemp -d /var/lib/blank-set-up/.set-up.XXXXXX)" || return 1
  if ! curl --fail --location --silent --show-error --retry 3 --retry-delay 1 \
    --connect-timeout 15 --speed-limit 512 --speed-time 20 \
    --output "$work/package.tar.gz" "$url"; then
    rm -rf "$work"
    log "The package could not be downloaded; trying again."
    return 1
  fi
  actual="$(hash_file "$work/package.tar.gz")"
  if [ "$(printf '%s' "$actual" | tr 'A-F' 'a-f')" != "$(printf '%s' "$sha" | tr 'A-F' 'a-f')" ]; then
    rm -rf "$work"
    log "The package did not match its SHA-256; trying again."
    return 1
  fi
  mkdir -p "$work/unpack"
  if ! tar -xzf "$work/package.tar.gz" -C "$work/unpack" 2>/dev/null; then
    rm -rf "$work"
    log "The package could not be unpacked; trying again."
    return 1
  fi
  pkg=""
  for dir in "$work/unpack"/blank-machine-*; do
    if [ -f "$dir/set-up" ]; then
      pkg="$dir"
      break
    fi
  done
  if [ -z "$pkg" ]; then
    rm -rf "$work"
    log "The package has no set-up program; trying again."
    return 1
  fi
  if ! "$pkg/set-up" < "$input"; then
    rm -rf "$work"
    log "The set-up did not finish; trying again."
    return 1
  fi
  rm -rf "$work"
  return 0
}

acquire_lock
delay=5
while :; do
  digest="$(request_digest 2>/dev/null || true)"
  if [ -z "$digest" ]; then
    sleep "$delay"
    delay=$((delay * 2))
    [ "$delay" -le 300 ] || delay=300
    continue
  fi
  if run_once; then
    after="$(request_digest 2>/dev/null || true)"
    if [ "$after" = "$digest" ]; then
      printf '%s\n' "$(date -u +%Y-%m-%dT%H:%M:%SZ)" > "$done_file"
      chmod 0644 "$done_file"
      rm -f "$input" "$url_file" "$sha_file"
      rmdir "$request" 2>/dev/null || true
      log "The machine is set up."
      exit 0
    fi
    delay=5
    continue
  fi
  sleep "$delay"
  delay=$((delay * 2))
  [ "$delay" -le 300 ] || delay=300
done
RUNNER_SCRIPT
chmod 0700 "$runner.tmp"
mv -f "$runner.tmp" "$runner"

unit=/etc/systemd/system/blank-set-up.service
mkdir -p /etc/systemd/system
cat > "$unit.tmp" <<'UNIT_TEXT'
[Unit]
Description=Set up Blank
Wants=network-online.target
After=network-online.target
ConditionPathExists=!/var/lib/blank-set-up/set-up-done

[Service]
Type=simple
ExecStart=/usr/local/lib/blank/blank-set-up-download
Restart=no
TimeoutStopSec=30

[Install]
WantedBy=multi-user.target
UNIT_TEXT
chmod 0644 "$unit.tmp"
mv -f "$unit.tmp" "$unit"

mkdir -p /var/lib/blank-set-up
chmod 0700 /var/lib/blank-set-up
rm -f /var/lib/blank-set-up/set-up-done
systemctl daemon-reload
systemctl enable blank-set-up.service >/dev/null 2>&1
systemctl restart --no-block blank-set-up.service
printf '%s\n' "Blank set-up has started."
