// Display helpers. Sizes follow the platform, matching the engine's fmt_bytes: on Windows
// 1 MB = 1024² bytes (as File Explorer shows them), elsewhere 1 MB = 1,000,000 bytes (as Finder).

const WINDOWS = typeof navigator !== "undefined" && /Windows/.test(navigator.userAgent);

/** "19 MB", "2.1 GB", "0.9 MB". `binary` defaults to the platform's convention. */
export function formatBytes(bytes: number, binary: boolean = WINDOWS): string {
  const [mbSize, perGb] = binary ? [1_048_576, 1024] : [1e6, 1000];
  const mb = bytes / mbSize;
  // Round to each unit's display precision before choosing it, so 999.6 MB reads "1.0 GB".
  const gbShown = Math.round(mb / (perGb / 10)) / 10;
  if (gbShown >= 1) return `${gbShown.toFixed(1)} GB`;
  const tenth = mb.toFixed(1);
  if (Number(tenth) >= 1) return `${Math.round(mb)} MB`;
  return `${tenth} MB`;
}

function clock(totalS: number): string {
  const s = Math.max(0, Math.floor(totalS));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const sec = String(s % 60).padStart(2, "0");
  return h > 0 ? `${h}:${String(m).padStart(2, "0")}:${sec}` : `${m}:${sec}`;
}

/** Video length, seconds floored: 74.37 → "1:14". */
export function formatDuration(seconds: number): string {
  return clock(seconds);
}

/** Time remaining, rounded: 75 → "1:15 left". */
export function formatEta(seconds: number): string {
  return `${clock(Math.round(seconds))} left`;
}

/** Resolution enum value to its label: "P1080" → "1080p". */
export function resLabel(res: string): string {
  return res === "Original" ? "Original" : `${res.slice(1)}p`;
}

/** "2160×3840". Probe reports display dimensions (rotation already applied), so no swapping. */
export function formatDims(width: number, height: number): string {
  return `${width}×${height}`;
}
