#!/usr/bin/env bash
# Development only: symlink Homebrew ffmpeg/ffprobe into src-tauri/binaries/ with host-triple
# names so tauri-build (externalBin) is satisfied. Release bundles use scripts/fetch-ffmpeg.sh.
# Never replaces a real file there (e.g. a release binary from fetch-ffmpeg.sh).
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
command -v brew >/dev/null 2>&1 || {
  echo "Homebrew not found: install it and run 'brew install ffmpeg', or use scripts/fetch-ffmpeg.sh" >&2
  exit 1
}
triple="$(rustc -vV | sed -n 's/host: //p')"
bin="$(brew --prefix)/bin"
dir="$root/src-tauri/binaries"
for t in ffmpeg ffprobe; do
  dst="$dir/$t-$triple"
  if [ -e "$dst" ] && [ ! -L "$dst" ]; then
    echo "$dst exists and is not a symlink; refusing to replace it (move it away first)" >&2
    exit 1
  fi
done
mkdir -p "$dir"
for t in ffmpeg ffprobe; do
  src="$(python3 -c 'import os,sys;print(os.path.realpath(sys.argv[1]))' "$bin/$t")"
  [ -x "$src" ] || { echo "$bin/$t not found (brew install ffmpeg)" >&2; exit 1; }
  ln -sfn "$src" "$dir/$t-$triple"
done
echo "linked ffmpeg/ffprobe for $triple"
