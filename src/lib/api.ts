// Typed wrappers over the Tauri commands and events (src-tauri/src/commands.rs).
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export type Codec = "h264" | "hevc";
export type Res = "Original" | "P2160" | "P1440" | "P1080" | "P720" | "P480";
export type Choice = { mode: "resolution"; value: Res } | { mode: "targetMb"; value: number };
export type Dest = { file: string } | { folder: string };

export interface VideoInfo {
  width: number;
  height: number;
  rotation: number;
  fps: number;
  durationS: number;
  sizeBytes: number;
  hasAudio: boolean;
  hdr: boolean;
  videoCodec: string;
  creationTime: string | null;
}
export interface FileItem {
  id: string;
  path: string;
  name: string;
  sizeBytes: number;
  info: VideoInfo;
  /** data: URL, or "" when no thumbnail could be made. */
  thumb: string;
}
export interface Rejected {
  name: string;
  reason: string;
}
export interface InitResult {
  encoders: { kind: string; codec: Codec }[];
  hasHardware: boolean;
}
export interface ResOption {
  res: Res;
  totalBytes: number;
}
export interface TargetOption {
  mb: number;
  totalBytes: number;
  blurry: boolean;
  minWatchableMb: number | null;
}
export interface Options {
  resolutions: ResOption[];
  targets: TargetOption[];
}
export type ItemEvent =
  | { kind: "progress"; id: string; fraction: number; etaS: number | null }
  | { kind: "redoing"; id: string }
  | { kind: "done"; id: string; bytes: number; output: string }
  | { kind: "failed"; id: string; reason: string }
  | { kind: "cancelled"; id: string };
export interface QueueSummary {
  done: number;
  failed: [string, string][];
  inBytes: number;
  outBytes: number;
  cancelled: boolean;
}
export interface QueueDone {
  summary: QueueSummary;
  text: string;
}
export interface EstimateRefined {
  res: Res;
  codec: Codec;
  totalBytes: number;
}

export const api = {
  init: () => invoke<InitResult>("init"),
  addPaths: (paths: string[]) => invoke<{ added: FileItem[]; rejected: Rejected[] }>("add_paths", { paths }),
  removeFile: (id: string) => invoke<void>("remove_file", { id }),
  clearFiles: () => invoke<void>("clear_files"),
  options: (codec: Codec) => invoke<Options>("options", { codec }),
  targetOption: (mb: number, codec: Codec) => invoke<TargetOption>("target_option", { mb, codec }),
  refine: (res: Res, codec: Codec) => invoke<void>("refine", { res, codec }),
  suggestedName: (choice: Choice, codec: Codec) => invoke<string>("suggested_name", { choice, codec }),
  export: (choice: Choice, codec: Codec, dest: Dest, background: boolean) =>
    invoke<void>("export", { choice, codec, dest, background }),
  cancelExport: () => invoke<void>("cancel_export"),
  setBackground: (on: boolean) => invoke<void>("set_background", { on }),
};

export const events = {
  onItem: (f: (e: ItemEvent) => void): Promise<UnlistenFn> => listen<ItemEvent>("item-event", (e) => f(e.payload)),
  onQueueDone: (f: (e: QueueDone) => void): Promise<UnlistenFn> => listen<QueueDone>("queue-done", (e) => f(e.payload)),
  onRefined: (f: (e: EstimateRefined) => void): Promise<UnlistenFn> =>
    listen<EstimateRefined>("estimate-refined", (e) => f(e.payload)),
};
