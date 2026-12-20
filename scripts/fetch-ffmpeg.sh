#!/usr/bin/env bash
# Installs static ffmpeg + ffprobe as Tauri sidecars in src-tauri/binaries/ using
# target-triple names (ffmpeg-aarch64-apple-darwin, ...).
#
# YOU choose the source: this script downloads nothing by default. Pass explicit URLs of
# the executables (not archives) for the host architecture, e.g.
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
  curl -fL --proto '=https' -o "$tmp/$name" "$url"
  if [ -n "$sha" ]; then
    echo "$sha  $tmp/$name" | shasum -a 256 -c - || { echo "checksum mismatch for $name" >&2; exit 1; }
  else
    echo "warning: no SHA256 given for $name; not verified" >&2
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
install -m 755 "$tmp/ffmpeg" "$root/src-tauri/binaries/ffmpeg-$triple"
install -m 755 "$tmp/ffprobe" "$root/src-tauri/binaries/ffprobe-$triple"
echo "installed ffmpeg-$triple and ffprobe-$triple"
