#!/usr/bin/env bash
# Pack a built Blank server and the Postgres programs as a machine download.
set -euo pipefail

usage="usage: $0 --binary <blank-server> --version <version> --arch x86_64 --out <folder>"
binary="" version="" arch="" out=""
while (($#)); do
  case "$1" in
    --binary | --version | --arch | --out)
      (($# >= 2)) || { echo "$usage" >&2; exit 2; }
      key=$1 value=$2
      shift 2
      case "$key" in
        --binary) binary=$value ;;
        --version) version=$value ;;
        --arch) arch=$value ;;
        --out) out=$value ;;
      esac
      ;;
    *)
      echo "$usage" >&2
      exit 2
      ;;
  esac
done
[[ -n $binary && -n $version && -n $out ]] || { echo "$usage" >&2; exit 2; }
[[ $arch == x86_64 ]] || { echo "unknown architecture: ${arch:-none}" >&2; exit 2; }
case "$version" in
  '' | *[!0-9A-Za-z.+_-]* | .* | -*) echo "bad version: $version" >&2; exit 2 ;;
esac
[[ -f $binary ]] || { echo "no program at $binary" >&2; exit 1; }

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo="$(cd "$here/../.." && pwd)"
postgres_version=17.12.0
postgres_url="https://github.com/theseus-rs/postgresql-binaries/releases/download/$postgres_version/postgresql-$postgres_version-x86_64-unknown-linux-gnu.tar.gz"
postgres_sha256=af316b6e42266ec0a153bdc9194e0b1b5f12c9ce4f0b13d9a96dfca77d9aaecc

sha256_of() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | awk '{ print $1 }'
  else
    shasum -a 256 "$1" | awk '{ print $1 }'
  fi
}

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
curl --fail --location --silent --show-error --retry 3 --retry-delay 2 \
  --connect-timeout 20 --speed-limit 1024 --speed-time 30 \
  --output "$work/postgres.tar.gz" "$postgres_url"
actual="$(sha256_of "$work/postgres.tar.gz")"
if [[ $actual != "$postgres_sha256" ]]; then
  echo "wrong SHA-256 for $postgres_url: got $actual" >&2
  exit 1
fi
mkdir -p "$work/extract"
tar -xzf "$work/postgres.tar.gz" -C "$work/extract"
pg_dir=""
for candidate in "$work/extract"/*/; do
  if [[ -d $candidate/bin && -d $candidate/lib && -d $candidate/share ]]; then
    pg_dir=${candidate%/}
    break
  fi
done
[[ -n $pg_dir ]] || { echo "the Postgres archive has no programs" >&2; exit 1; }
pg_dir="$(cd "$pg_dir" && pwd)"

top="blank-machine-$version"
root="$work/root/$top"
mkdir -p "$root/bin" "$root/postgres" "$root/licenses/postgres"
cp "$binary" "$root/bin/blank-server"
chmod 0755 "$root/bin/blank-server"
printf '%s\n' "$version" > "$root/VERSION"
cp "$here/set-up" "$root/set-up"
cp "$here/blank-server.service" "$root/blank-server.service"
chmod 0755 "$root/set-up"
cp -Rp "$pg_dir" "$root/postgres/$postgres_version"
cp "$repo/LICENSE" "$root/licenses/Blank-LICENSE"
cp "$repo/NOTICE.md" "$root/licenses/Blank-NOTICE.md"
cp "$repo/crates/blank_ui/assets/icons/LICENSE-lucide.txt" "$root/licenses/LICENSE-lucide.txt"
cp "$pg_dir/LICENSE" "$root/licenses/postgres/LICENSE"
cp "$pg_dir/COPYRIGHT" "$root/licenses/postgres/COPYRIGHT"
if [[ -d $pg_dir/dependency-notices ]]; then
  cp -Rp "$pg_dir/dependency-notices" "$root/licenses/postgres/"
fi
if [[ -f $pg_dir/README.md ]]; then
  cp "$pg_dir/README.md" "$root/licenses/postgres/README.md"
fi

mkdir -p "$out"
built="$out/$top-linux-x86_64.tar.gz"
python3 - "$work/root" "$top" "$built" <<'PY'
import gzip
import os
import sys
import tarfile

root, top, out = sys.argv[1:4]


def entries(rel):
    full = os.path.join(root, rel)
    info = os.lstat(full)
    if os.path.islink(full):
        yield rel, full, info, "link"
    elif os.path.isdir(full):
        yield rel, full, info, "dir"
        for name in sorted(os.listdir(full)):
            yield from entries(rel + "/" + name)
    elif os.path.isfile(full):
        yield rel, full, info, "file"


with open(out, "wb") as raw:
    with gzip.GzipFile(filename="", mode="wb", fileobj=raw, mtime=0, compresslevel=9) as gz:
        with tarfile.open(fileobj=gz, mode="w", format=tarfile.GNU_FORMAT) as archive:
            for rel, full, info, kind in entries(top):
                item = tarfile.TarInfo(name=rel)
                item.uid = 0
                item.gid = 0
                item.uname = "root"
                item.gname = "root"
                item.mtime = 0
                if kind == "dir":
                    item.type = tarfile.DIRTYPE
                    item.mode = 0o755
                    archive.addfile(item)
                elif kind == "link":
                    item.type = tarfile.SYMTYPE
                    item.linkname = os.readlink(full)
                    item.mode = 0o777
                    archive.addfile(item)
                else:
                    item.type = tarfile.REGTYPE
                    item.mode = 0o755 if info.st_mode & 0o111 else 0o644
                    item.size = info.st_size
                    with open(full, "rb") as data:
                        archive.addfile(item, data)
PY
