#!/usr/bin/env bash
# Pack a built Linux Blank program as a single-file AppImage.
set -euo pipefail

usage="usage: $0 --binary <path to blank> --version <version> --arch <x86_64|aarch64> --out <folder> --voice <file>"
binary="" version="" arch="" out="" voice=""
while (($#)); do
  case "$1" in
    --binary | --version | --arch | --out | --voice)
      (($# >= 2)) || { echo "$usage" >&2; exit 2; }
      key=$1 value=$2
      shift 2
      case "$key" in
        --binary) binary=$value ;;
        --version) version=$value ;;
        --arch) arch=$value ;;
        --out) out=$value ;;
        --voice) voice=$value ;;
      esac
      ;;
    *)
      echo "$usage" >&2
      exit 2
      ;;
  esac
done
[[ -n $binary && -n $version && -n $arch && -n $out && -n $voice ]] || { echo "$usage" >&2; exit 2; }
case "$arch" in
  x86_64)
    appimagetool_sha256=ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0
    runtime_sha256=2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d
    ;;
  aarch64)
    appimagetool_sha256=f0837e7448a0c1e4e650a93bb3e85802546e60654ef287576f46c71c126a9158
    runtime_sha256=00cbdfcf917cc6c0ff6d3347d59e0ca1f7f45a6df1a428a0d6d8a78664d87444
    ;;
  *)
    echo "unknown architecture: ${arch:-none}" >&2
    exit 2
    ;;
esac
[[ -f $binary ]] || { echo "no program at $binary" >&2; exit 1; }
[[ -f $voice ]] || { echo "no voice pack at $voice" >&2; exit 1; }

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo="$(cd "$here/../.." && pwd)"
appimagetool_version=1.9.1
runtime_version=20251108
# Shared libraries to carry beside the program, because a desktop system is not sure
# to have the same version of them.
bundle=(libssl.so.3 libcrypto.so.3 libxkbcommon-x11.so.0 libxcb-xkb.so.1)

sha256_of() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | awk '{ print $1 }'
  else
    shasum -a 256 "$1" | awk '{ print $1 }'
  fi
}

fetch() {
  local url=$1 destination=$2 expected=$3 actual
  curl --fail --location --silent --show-error --retry 3 --output "$destination" "$url"
  actual="$(sha256_of "$destination")"
  if [[ $actual != "$expected" ]]; then
    echo "wrong SHA-256 for $url: got $actual" >&2
    exit 1
  fi
}

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
fetch "https://github.com/AppImage/appimagetool/releases/download/$appimagetool_version/appimagetool-$arch.AppImage" \
  "$work/appimagetool" "$appimagetool_sha256"
fetch "https://github.com/AppImage/type2-runtime/releases/download/$runtime_version/runtime-$arch" \
  "$work/runtime" "$runtime_sha256"
chmod +x "$work/appimagetool"

appdir="$work/Blank.AppDir"
icon="$repo/crates/blank/assets/brand/icon_512x512.png"
mkdir -p "$appdir/usr/bin" "$appdir/usr/lib" "$appdir/usr/share/icons/hicolor/512x512/apps" \
  "$appdir/usr/share/doc/blank" "$appdir/usr/share/blank/voice"
install -m 755 "$binary" "$appdir/usr/bin/blank"
install -m 644 "$voice" "$appdir/usr/share/blank/voice/$(basename "$voice")"
install -m 644 "$icon" "$appdir/usr/share/icons/hicolor/512x512/apps/dev.blank.app.png"
install -m 644 "$icon" "$appdir/dev.blank.app.png"
install -m 644 "$repo/NOTICE.md" "$appdir/usr/share/doc/blank/NOTICE.md"
install -m 644 "$repo/crates/blank_ui/assets/icons/LICENSE-lucide.txt" \
  "$appdir/usr/share/doc/blank/LICENSE-lucide.txt"
ln -s dev.blank.app.png "$appdir/.DirIcon"

cat > "$appdir/dev.blank.app.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=Blank
Comment=Open Excel, Word and PDF files
Exec=blank %f
Icon=dev.blank.app
Terminal=false
Categories=Office;
EOF

cat > "$appdir/AppRun" <<'EOF'
#!/bin/sh
base="${APPDIR:-$(dirname "$(readlink -f "$0")")}"
LD_LIBRARY_PATH="$base/usr/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
export LD_LIBRARY_PATH
exec "$base/usr/bin/blank" "$@"
EOF
chmod +x "$appdir/AppRun"

for soname in "${bundle[@]}"; do
  path="$(ldd "$binary" | awk -v soname="$soname" '$1 == soname { print $3; exit }')"
  if [[ -z $path || ! -f $path ]]; then
    echo "missing shared library $soname on this machine" >&2
    exit 1
  fi
  install -m 644 "$(readlink -f "$path")" "$appdir/usr/lib/$soname"
done

built="$work/Blank.AppImage"
APPIMAGE_EXTRACT_AND_RUN=1 ARCH="$arch" VERSION="$version" "$work/appimagetool" \
  --no-appstream --runtime-file "$work/runtime" "$appdir" "$built"
mkdir -p "$out"
mv -f "$built" "$out/Blank-$version-linux-$arch.AppImage"
