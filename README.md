# Squeeze

Desktop video compressor (Tauri 2 + Svelte 5 + a Rust `engine` crate driving FFmpeg).
Drop videos, pick a resolution or target size, export MP4.

## Install

Download the `.dmg` from [Releases](https://github.com/aditya02091997/squeeze/releases) (Apple silicon Macs only), open it and drag Squeeze to Applications. The app isn't signed or notarized, so macOS blocks the first launch:

1. Open Squeeze. When macOS says it can't verify the app, close the message.
2. Open **System Settings → Privacy & Security**, scroll down, and click **Open Anyway** next to Squeeze.

## Dev setup

- Rust (stable, via rustup) and Node 20+.
- FFmpeg on the dev machine: `brew install ffmpeg`. Dev builds look for it via `SQUEEZE_FFMPEG_DIR`, then PATH, then Homebrew (`/opt/homebrew/bin`, `/usr/local/bin`); they never use the sidecars.
- `npm install`
- `scripts/dev-sidecars.sh` (symlinks Homebrew ffmpeg/ffprobe into `src-tauri/binaries/`; `externalBin` makes even `tauri dev` require them to exist). Development only: release bundles need `scripts/fetch-ffmpeg.sh`. It refuses to replace a real (non-symlink) file there.
- `npm run tauri dev`

## Tests

- `cargo test -p engine`
- `npx vitest run`

## Gate harness

Generate test clips, then run the real-encode gate:

```
scripts/make-testclips.sh
cargo run --release -p engine --example gate
```

## Packaging

1. Pick a static FFmpeg/FFprobe build and install it as sidecars (you choose the source; nothing is downloaded by default):
   ```
   FFMPEG_URL=... FFPROBE_URL=... FFMPEG_SHA256=... FFPROBE_SHA256=... scripts/fetch-ffmpeg.sh
   ```
   URLs may point at the executables or at `.zip` files each holding one. Tested with Martin Riedl's static 9.1 arm64 build (GPL v3, includes VideoToolbox, libx264, libx265):
   ```
   B=https://ffmpeg.martin-riedl.de/download/macos/arm64/1795207104_9.1
   FFMPEG_URL=$B/ffmpeg.zip FFPROBE_URL=$B/ffprobe.zip \
   FFMPEG_SHA256=1f66e9a690a7f1c9e60b012379f8869c11818d1797f45b21dbb2f2564ba61ae1 \
   FFPROBE_SHA256=6ef2df5f575042923a28537ab37adf936f28bf3e7b85de23a1447ed447ec1dbd \
   scripts/fetch-ffmpeg.sh
   ```
   That gives a 60 MB `.dmg` (132 MB installed). Dev symlinks in `src-tauri/binaries/` are replaced, never written through.
   The script is macOS-only and rejects universal binaries. On Windows, place the sidecars manually as `ffmpeg-x86_64-pc-windows-msvc.exe` and `ffprobe-x86_64-pc-windows-msvc.exe`.
   The script verifies the checksum, that the binary is a Mach-O for this arch, and that it links only system libraries, then writes `src-tauri/binaries/ffmpeg-<triple>` and `ffprobe-<triple>` (gitignored).
2. `npm run tauri build -- --bundles app,dmg`

The `.dmg` runs only on the architecture of the Mac that built it (the fetch script rejects universal binaries). A universal build, which the PRD asks for, is future work. Windows builds are untested.

At runtime a release build looks for the sidecars next to its executable, then `SQUEEZE_FFMPEG_DIR`, then PATH, then Homebrew. Dev builds skip the executable-dir lookup (see Dev setup). Set `SQUEEZE_TIMING=1` to print startup timing to stderr.

### Unsigned builds

Builds are not code-signed or notarized. On macOS, allow the first launch under System Settings → Privacy & Security → Open Anyway (see Install; current macOS no longer offers right-click → Open for unsigned apps). On Windows, SmartScreen shows "Run anyway" under More info.

### Licensing

Squeeze is licensed under the GNU General Public License v3.0 or later; see [LICENSE](LICENSE).

FFmpeg builds that include libx264/libx265 are GPL. Distributing such a build makes the bundle subject to the GPL (offer source, include the license text).
