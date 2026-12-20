// Display helpers. Sizes are decimal (1 MB = 1,000,000 bytes), matching the engine's fmt_bytes.

/** "19 MB", "2.1 GB", "0.9 MB". */
export function formatBytes(bytes: number): string {
  const mb = bytes / 1e6;
  // Round to each unit's display precision before choosing it, so 999.6 MB reads "1.0 GB".
  const gbShown = Math.round(mb / 100) / 10;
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

/** Dropdown label: "1080p · ~19 MB". */
export function optionLabel(label: string, bytes: number, approx: boolean): string {
  return `${label} · ${approx ? "~" : ""}${formatBytes(bytes)}`;
}

/** Resolution enum value to its label: "P1080" → "1080p". */
export function resLabel(res: string): string {
  return res === "Original" ? "Original" : `${res.slice(1)}p`;
}

/** Target size label: per file, plus the batch total when there is more than one file. */
export function targetLabel(mb: number, totalBytes: number, count: number): string {
  const per = `${Number.isInteger(mb) ? mb : mb.toFixed(1)} MB`;
  return count > 1 ? `${per} · ≤ ${formatBytes(totalBytes)} total` : per;
}

/** "2160×3840". Probe reports display dimensions (rotation already applied), so no swapping. */
export function formatDims(width: number, height: number): string {
  return `${width}×${height}`;
}
