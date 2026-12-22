// App state machine: drop → configure → exporting → done. No Tauri imports here, so
// Vitest can drive it directly; the page wires it to `api`/`events`.
import type {
  Codec, EstimateRefined, FileItem, ItemEvent, Options, QueueDone, Rejected, Res, TargetOption,
} from "./api";

export type Mode = "resolution" | "target";
export type Phase = "drop" | "configure" | "exporting" | "done";

/** Where persisted preferences live. The app passes plugin-store; tests pass a Map-backed fake. */
export interface PrefStorage {
  get(key: string): Promise<unknown>;
  set(key: string, value: unknown): Promise<void>;
}

/** A single file is exported through a save dialog, a batch into a folder. */
export function exportTarget(count: number): "file" | "folder" {
  return count === 1 ? "file" : "folder";
}

export interface ItemProgress {
  status: "queued" | "running" | "done" | "failed" | "cancelled";
  fraction: number;
  etaS: number | null;
  bytes?: number;
  /** The path actually written (done items only). */
  output?: string;
  reason?: string;
  /** The first encode came out bigger than the source and a smaller one is running. */
  redo?: boolean;
}

/** An estimate this close to the source's size may not come out smaller (estimates run ±20%). */
const MAY_NOT_SHRINK = 0.8;

export const DEFAULT_TARGET_MB = 20;

export class AppStore {
  files = $state<FileItem[]>([]);
  rejected = $state<Rejected[]>([]);
  stage = $state<"idle" | "exporting" | "done">("idle");

  mode = $state<Mode>("resolution");
  codec = $state<Codec>("h264");
  res = $state<Res | null>(null);
  /** A preset in MB, or "custom" to use `customMb`. */
  targetMb = $state<number | "custom">(DEFAULT_TARGET_MB);
  customMb = $state<number | null>(null);
  customTarget = $state<TargetOption | null>(null);
  background = $state(false);

  /** True once the backend's `init` has resolved; options aren't asked for before then. */
  ready = $state(false);
  /** The backend couldn't start (e.g. FFmpeg missing). */
  initError = $state("");
  options = $state<Options | null>(null);
  /** Why the size estimates couldn't be fetched; shown by the readout, not the Export row. */
  optionsError = $state("");
  /** Refined totals keyed "res|codec", for the current file set only. */
  refined = $state<Record<string, number>>({});
  /** The refine request whose result we are waiting for. */
  private pending: { res: Res; codec: Codec } | null = null;

  items = $state<Record<string, ItemProgress>>({});
  doneText = $state("");
  exportError = $state("");
  /** What the user picked in the export dialog; Reveal falls back to it. */
  dest = $state<string | null>(null);
  /** One-line feedback shown in configure, e.g. after a cancel that kept some files. */
  notice = $state("");
  /** True from the Export click until the export starts or is abandoned (dialog open, etc.). */
  starting = $state(false);

  phase: Phase = $derived(
    this.stage === "exporting" ? "exporting" : this.stage === "done" ? "done" : this.files.length ? "configure" : "drop",
  );

  overallFraction = $derived.by(() => {
    const ids = this.files.map((f) => f.id);
    if (!ids.length) return 0;
    let sum = 0;
    for (const id of ids) {
      const it = this.items[id];
      if (!it) continue;
      sum += it.status === "running" || it.status === "queued" ? it.fraction : 1;
    }
    return sum / ids.length;
  });

  /** Reveal the first file that was actually written, in list order; else the chosen destination. */
  revealPath = $derived.by(() => {
    for (const f of this.files) {
      const out = this.items[f.id]?.output;
      if (out) return out;
    }
    return this.dest;
  });

  constructor(private storage: PrefStorage) {}

  markReady(): void {
    this.ready = true;
  }

  async loadPrefs(): Promise<void> {
    const mode = await this.storage.get("mode");
    const codec = await this.storage.get("codec");
    if (mode === "resolution" || mode === "target") this.mode = mode;
    if (codec === "h264" || codec === "hevc") this.codec = codec;
  }

  async setMode(mode: Mode): Promise<void> {
    this.mode = mode;
    await this.storage.set("mode", mode);
  }

  async setCodec(codec: Codec): Promise<void> {
    this.codec = codec;
    await this.storage.set("codec", codec);
  }

  addFiles(added: FileItem[], rejected: Rejected[]): void {
    this.rejected = [...this.rejected, ...rejected];
    if (added.length) {
      this.files = [...this.files, ...added];
      this.filesChanged();
    }
  }

  removeFile(id: string): void {
    this.files = this.files.filter((f) => f.id !== id);
    this.filesChanged();
  }

  dismissRejected(index: number): void {
    this.rejected = this.rejected.filter((_, i) => i !== index);
  }

  /** "Start over": back to the drop state with selections kept. */
  clear(): void {
    this.files = [];
    this.rejected = [];
    this.items = {};
    this.doneText = "";
    this.exportError = "";
    this.dest = null;
    this.notice = "";
    this.stage = "idle";
    this.filesChanged();
  }

  private filesChanged(): void {
    this.refined = {};
    this.pending = null;
    this.customTarget = null;
    this.optionsError = "";
    if (!this.files.length) this.options = null;
  }

  /** New instant options for the current files and codec; picks a default preset if needed. */
  setOptions(options: Options): void {
    this.options = options;
    this.optionsError = "";
    const avail = options.resolutions.map((r) => r.res);
    if (!this.res || !avail.includes(this.res)) {
      this.res = avail.includes("P1080") ? "P1080" : (avail.find((r) => r !== "Original") ?? avail[0] ?? null);
    }
  }

  /** Call just before invoking `refine(res, codec)`. */
  requestRefine(res: Res, codec: Codec): void {
    this.pending = { res, codec };
  }

  /** Applies a refined total if it answers the current selection; stale ones are dropped. */
  applyRefined(e: EstimateRefined): boolean {
    const p = this.pending;
    if (!p || p.res !== e.res || p.codec !== e.codec) return false;
    if (e.res !== this.res || e.codec !== this.codec) return false;
    this.refined = { ...this.refined, [`${e.res}|${e.codec}`]: e.totalBytes };
    return true;
  }

  /** Total for a resolution: refined for the current codec if known, else the instant estimate. */
  /** True when an estimate of `bytes` for the current files is close enough to their size to not shrink. */
  mayNotShrink(bytes: number): boolean {
    const src = this.files.reduce((n, f) => n + f.sizeBytes, 0);
    return src > 0 && bytes >= MAY_NOT_SHRINK * src;
  }

  resTotal(res: Res): { bytes: number; refined: boolean } {
    const r = this.refined[`${res}|${this.codec}`];
    if (r !== undefined) return { bytes: r, refined: true };
    const inst = this.options?.resolutions.find((o) => o.res === res);
    return { bytes: inst?.totalBytes ?? 0, refined: false };
  }

  /** The target option shown for the current target selection (preset or custom). */
  get selectedTarget(): TargetOption | null {
    if (this.targetMb === "custom") return this.customTarget;
    const mb = this.targetMb;
    return this.options?.targets.find((t) => t.mb === mb) ?? null;
  }

  /** The MB value in effect in target mode, or null if the custom field is empty/invalid. */
  get effectiveTargetMb(): number | null {
    if (this.targetMb !== "custom") return this.targetMb;
    const v = this.customMb;
    return typeof v === "number" && Number.isFinite(v) && v > 0 ? v : null;
  }

  startExport(): void {
    const items: Record<string, ItemProgress> = {};
    for (const f of this.files) items[f.id] = { status: "queued", fraction: 0, etaS: null };
    this.items = items;
    this.exportError = "";
    this.doneText = "";
    this.notice = "";
    this.stage = "exporting";
  }

  applyItemEvent(e: ItemEvent): void {
    const prev = this.items[e.id] ?? { status: "queued", fraction: 0, etaS: null };
    let next: ItemProgress;
    switch (e.kind) {
      case "progress":
        // May go backwards after a hardware→software retry: show whatever is latest.
        next = { status: "running", fraction: e.fraction, etaS: e.etaS, redo: prev.redo };
        break;
      case "redoing":
        next = { status: "running", fraction: 0, etaS: null, redo: true };
        break;
      case "done":
        next = { status: "done", fraction: 1, etaS: null, bytes: e.bytes, output: e.output };
        break;
      case "failed":
        next = { ...prev, status: "failed", etaS: null, reason: e.reason };
        break;
      case "cancelled":
        next = { ...prev, status: "cancelled", etaS: null };
        break;
    }
    this.items = { ...this.items, [e.id]: next };
  }

  finish(d: QueueDone): void {
    if (d.summary.cancelled) {
      this.items = {};
      this.stage = "idle";
      this.notice = d.summary.done > 0 ? `Cancelled · ${d.text} saved` : "";
      return;
    }
    this.doneText = d.text;
    this.stage = "done";
  }

  /** Guards Export against double clicks; false if a start is already in flight or running. */
  claimStart(): boolean {
    if (this.starting || this.stage !== "idle") return false;
    this.starting = true;
    return true;
  }

  releaseStart(): void {
    this.starting = false;
  }

  /** The export command was rejected before starting. */
  exportFailed(message: string): void {
    this.stage = "idle";
    this.items = {};
    this.exportError = message;
  }
}
