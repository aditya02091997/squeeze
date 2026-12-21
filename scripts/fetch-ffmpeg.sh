#!/usr/bin/env bash
# Installs static ffmpeg + ffprobe as Tauri sidecars in src-tauri/binaries/ using
# target-triple names (ffmpeg-aarch64-apple-darwin, ...).
#
# YOU choose the source: this script downloads nothing by default. Pass explicit URLs of
# the executables, or .zip files each holding one, for the host architecture, e.g.
#   FFMPEG_URL=https://.../ffmpeg FFPROBE_URL=https://.../ffprobe \
#   FFMPEG_SHA256=<hex> FFPROBE_SHA256=<hex> scripts/fetch-ffmpeg.sh
# Builds with libx264/libx265 are GPL: shipping them makes the app's distribution GPL-bound.
set -euo pipefail

: "${FFMPEG_URL:?set FFMPEG_URL to a static ffmpeg executable}"
: "${FFPROBE_URL:?set FFPROBE_URL to a static ffprobe executable}"

root="$(cd "$(dirname "$0")/.." && pwd)"
triple="$(rustc -vV | sed -n 's/host: //p')"
case "$triple" in
  aarch64-apple-darwin) arch=arm64 ;;
  x86_64-apple-darwin) arch=x86_64 ;;
  *) echo "unsupported host $triple (macOS only)" >&2; exit 1 ;;
esac

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

fetch() { # name url sha
  local name=$1 url=$2 sha=${3:-}
  local dl="$tmp/dl-$name"
  mkdir "$dl"
  curl -fL --proto '=https' -o "$dl/download" "$url"
  if [ -n "$sha" ]; then
    echo "$sha  $dl/download" | shasum -a 256 -c - || { echo "checksum mismatch for $name" >&2; exit 1; }
  else
    echo "warning: no SHA256 given for $name; not verified" >&2
  fi
  # A .zip holding the one executable, or the executable itself.
  if file "$dl/download" | grep -q "Zip archive"; then
    mkdir "$dl/unzipped"
    unzip -q "$dl/download" -d "$dl/unzipped"
    local found
    found="$(find "$dl/unzipped" -type f -name "$name" | head -n 1)"
    [ -n "$found" ] || { echo "no $name inside the zip" >&2; exit 1; }
    mv "$found" "$tmp/$name"
  else
    mv "$dl/download" "$tmp/$name"
  fi
  chmod +x "$tmp/$name"
  file "$tmp/$name" | grep -q "Mach-O.*executable.*$arch" || { echo "$name is not a Mach-O $arch executable" >&2; exit 1; }
  # Portable = links only system libraries.
  if otool -L "$tmp/$name" | tail -n +2 | awk '{print $1}' | grep -Ev '^(/usr/lib/|/System/)'; then
    echo "$name links non-system libraries (not static/portable)" >&2
    exit 1
  fi
}

fetch ffmpeg "$FFMPEG_URL" "${FFMPEG_SHA256:-}"
fetch ffprobe "$FFPROBE_URL" "${FFPROBE_SHA256:-}"

mkdir -p "$root/src-tauri/binaries"
# Dev symlinks (scripts/dev-sidecars.sh) are replaced, never written through.
for t in ffmpeg ffprobe; do
  if [ -L "$root/src-tauri/binaries/$t-$triple" ]; then rm "$root/src-tauri/binaries/$t-$triple"; fi
done
install -m 755 "$tmp/ffmpeg" "$root/src-tauri/binaries/ffmpeg-$triple"
install -m 755 "$tmp/ffprobe" "$root/src-tauri/binaries/ffprobe-$triple"
echo "installed ffmpeg-$triple and ffprobe-$triple"
