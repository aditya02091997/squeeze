# Squeeze

Desktop video compressor (Tauri 2 + Svelte 5 + a Rust `engine` crate driving FFmpeg).
Drop videos, pick a resolution or target size, export MP4.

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
   The script is macOS-only and rejects universal binaries. On Windows, place the sidecars manually as `ffmpeg-x86_64-pc-windows-msvc.exe` and `ffprobe-x86_64-pc-windows-msvc.exe`.
   The script verifies the checksum, that the binary is a Mach-O for this arch, and that it links only system libraries, then writes `src-tauri/binaries/ffmpeg-<triple>` and `ffprobe-<triple>` (gitignored).
2. `npm run tauri build -- --bundles app,dmg`

The `.dmg` runs only on the architecture of the Mac that built it (the fetch script rejects universal binaries). A universal build, which the PRD asks for, is future work. Windows builds are untested.

At runtime a release build looks for the sidecars next to its executable, then `SQUEEZE_FFMPEG_DIR`, then PATH, then Homebrew. Dev builds skip the executable-dir lookup (see Dev setup). Set `SQUEEZE_TIMING=1` to print startup timing to stderr.

### Unsigned builds

Builds are not code-signed or notarized. On macOS, right-click the app and choose Open the first time. On Windows, SmartScreen shows "Run anyway" under More info.

### Licensing

FFmpeg builds that include libx264/libx265 are GPL. Distributing such a build makes the bundle subject to the GPL (offer source, include the license text).
