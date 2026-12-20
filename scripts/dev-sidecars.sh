#!/usr/bin/env bash
# Development only: symlink Homebrew ffmpeg/ffprobe into src-tauri/binaries/ with host-triple
# names so tauri-build (externalBin) is satisfied. Release bundles use scripts/fetch-ffmpeg.sh.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
triple="$(rustc -vV | sed -n 's/host: //p')"
bin="$(brew --prefix)/bin"
mkdir -p "$root/src-tauri/binaries"
for t in ffmpeg ffprobe; do
  src="$(python3 -c 'import os,sys;print(os.path.realpath(sys.argv[1]))' "$bin/$t")"
  [ -x "$src" ] || { echo "$bin/$t not found (brew install ffmpeg)" >&2; exit 1; }
  ln -sfn "$src" "$root/src-tauri/binaries/$t-$triple"
done
echo "linked ffmpeg/ffprobe for $triple"
