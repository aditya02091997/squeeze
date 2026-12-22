import { describe, expect, it } from "vitest";
import { AppStore, exportTarget, type PrefStorage } from "./store.svelte";
import type { FileItem, Options } from "./api";

function memStorage(init: Record<string, unknown> = {}): PrefStorage & { data: Record<string, unknown> } {
  const data = { ...init };
  return {
    data,
    async get(k) { return data[k]; },
    async set(k, v) { data[k] = v; },
  };
}

function file(id: string, w = 1920, h = 1080): FileItem {
  return {
    id, path: `/v/${id}.mov`, name: `${id}.mov`, sizeBytes: 100e6, thumb: "",
    info: { width: w, height: h, rotation: 0, fps: 30, durationS: 60, sizeBytes: 100e6,
      hasAudio: true, hdr: false, videoCodec: "h264", creationTime: null },
  };
}

const opts: Options = {
  resolutions: [
    { res: "Original", totalBytes: 90e6 },
    { res: "P1080", totalBytes: 30e6 },
    { res: "P720", totalBytes: 15e6 },
    { res: "P480", totalBytes: 8e6 },
  ],
  targets: [10, 20, 25, 50, 100].map((mb) => ({ mb, totalBytes: mb * 1e6, blurry: false, minWatchableMb: null })),
};

describe("AppStore", () => {
  it("drop_state_until_files_added", () => {
    const s = new AppStore(memStorage());
    expect(s.phase).toBe("drop");
    s.addFiles([], [{ name: "a.txt", reason: "Not a supported video" }]);
    expect(s.phase).toBe("drop");
    expect(s.rejected).toHaveLength(1);
    s.addFiles([file("1")], []);
    expect(s.phase).toBe("configure");
  });

  it("removing_last_file_returns_to_drop", () => {
    const s = new AppStore(memStorage());
    s.addFiles([file("1"), file("2")], []);
    s.removeFile("1");
    expect(s.phase).toBe("configure");
    s.removeFile("2");
    expect(s.phase).toBe("drop");
  });

  it("mode_and_codec_persisted", async () => {
    const st = memStorage();
    const s = new AppStore(st);
    await s.loadPrefs();
    expect(s.mode).toBe("resolution");
    expect(s.codec).toBe("h264");
    await s.setMode("target");
    await s.setCodec("hevc");
    expect(st.data).toEqual({ mode: "target", codec: "hevc" });

    const s2 = new AppStore(st);
    await s2.loadPrefs();
    expect(s2.mode).toBe("target");
    expect(s2.codec).toBe("hevc");

    const bad = new AppStore(memStorage({ mode: "weird", codec: 3 }));
    await bad.loadPrefs();
    expect(bad.mode).toBe("resolution");
    expect(bad.codec).toBe("h264");
  });

  it("export_single_uses_save_dialog_batch_uses_folder", () => {
    expect(exportTarget(1)).toBe("file");
    expect(exportTarget(2)).toBe("folder");
    expect(exportTarget(7)).toBe("folder");
  });

  it("default_preset_is_1080p_else_highest_below_original", () => {
    const s = new AppStore(memStorage());
    s.addFiles([file("1")], []);
    s.setOptions(opts);
    expect(s.res).toBe("P1080");
    expect(s.targetMb).toBe(20);

    const s2 = new AppStore(memStorage());
    s2.addFiles([file("1", 1280, 720)], []);
    s2.setOptions({ ...opts, resolutions: [opts.resolutions[0], opts.resolutions[2], opts.resolutions[3]] });
    expect(s2.res).toBe("P720");
  });

  it("refined_estimate_replaces_instant_only_for_matching_codec", () => {
    const s = new AppStore(memStorage());
    s.addFiles([file("1")], []);
    s.setOptions(opts);
    s.requestRefine("P1080", "h264");
    expect(s.resTotal("P1080")).toEqual({ bytes: 30e6, refined: false });

    // Other codec: ignored.
    expect(s.applyRefined({ res: "P1080", codec: "hevc", totalBytes: 10e6 })).toBe(false);
    expect(s.resTotal("P1080").bytes).toBe(30e6);
    // Other resolution than the selection: ignored.
    expect(s.applyRefined({ res: "P720", codec: "h264", totalBytes: 12e6 })).toBe(false);
    expect(s.resTotal("P720").bytes).toBe(15e6);
    // Matching: replaces.
    expect(s.applyRefined({ res: "P1080", codec: "h264", totalBytes: 25e6 })).toBe(true);
    expect(s.resTotal("P1080")).toEqual({ bytes: 25e6, refined: true });

    // The file set changes: refined values are dropped and late events for the old set ignored.
    s.addFiles([file("2")], []);
    expect(s.resTotal("P1080").refined).toBe(false);
    expect(s.applyRefined({ res: "P1080", codec: "h264", totalBytes: 26e6 })).toBe(false);

    // Switching codec makes the old refined value stale for display.
    s.requestRefine("P1080", "h264");
    s.applyRefined({ res: "P1080", codec: "h264", totalBytes: 50e6 });
    s.codec = "hevc";
    expect(s.resTotal("P1080").refined).toBe(false);
  });

  it("item events drive progress, including going backwards", () => {
    const s = new AppStore(memStorage());
    s.addFiles([file("1"), file("2")], []);
    s.startExport();
    expect(s.phase).toBe("exporting");
    s.applyItemEvent({ kind: "progress", id: "1", fraction: 0.6, etaS: 10 });
    s.applyItemEvent({ kind: "progress", id: "1", fraction: 0.1, etaS: 50 });
    expect(s.items["1"].fraction).toBe(0.1);
    s.applyItemEvent({ kind: "done", id: "1", bytes: 5e6, output: "/o/1.mp4" });
    s.applyItemEvent({ kind: "failed", id: "2", reason: "boom" });
    expect(s.overallFraction).toBe(1);
    s.finish({ summary: { done: 1, failed: [["2", "boom"]], inBytes: 1, outBytes: 1, cancelled: false }, text: "1 video" });
    expect(s.phase).toBe("done");
    expect(s.doneText).toBe("1 video");
  });

  it("a redo is flagged and stays flagged through its progress", () => {
    const s = new AppStore(memStorage());
    s.addFiles([file("1")], []);
    s.startExport();
    s.applyItemEvent({ kind: "progress", id: "1", fraction: 1, etaS: 0 });
    expect(s.items["1"].redo).toBeFalsy();
    s.applyItemEvent({ kind: "redoing", id: "1" });
    expect(s.items["1"]).toMatchObject({ status: "running", fraction: 0, etaS: null, redo: true });
    s.applyItemEvent({ kind: "progress", id: "1", fraction: 0.4, etaS: 30 });
    expect(s.items["1"]).toMatchObject({ fraction: 0.4, redo: true });
    s.applyItemEvent({ kind: "done", id: "1", bytes: 5e6, output: "/o/1.mp4" });
    expect(s.items["1"].status).toBe("done");
  });

  it("warns when an estimate is close to the source size", () => {
    const s = new AppStore(memStorage());
    s.addFiles([file("1")], []);
    const src = s.files[0].sizeBytes;
    expect(s.mayNotShrink(0.79 * src)).toBe(false);
    expect(s.mayNotShrink(0.84 * src)).toBe(true);
    expect(s.mayNotShrink(src)).toBe(true);
    expect(s.mayNotShrink(0)).toBe(false);
  });

  it("cancelled queue returns to configure", () => {
    const s = new AppStore(memStorage());
    s.addFiles([file("1")], []);
    s.startExport();
    s.finish({ summary: { done: 0, failed: [], inBytes: 0, outBytes: 0, cancelled: true }, text: "" });
    expect(s.phase).toBe("configure");
  });

  it("reveal_targets_first_real_output_else_dest", () => {
    const s = new AppStore(memStorage());
    s.addFiles([file("1"), file("2")], []);
    s.dest = "/out";
    s.startExport();
    expect(s.revealPath).toBe("/out");
    s.applyItemEvent({ kind: "failed", id: "1", reason: "boom" });
    s.applyItemEvent({ kind: "done", id: "2", bytes: 5, output: "/out/2_720p (2).mp4" });
    expect(s.revealPath).toBe("/out/2_720p (2).mp4");
  });

  it("cancel_with_finished_files_shows_notice", () => {
    const s = new AppStore(memStorage());
    s.addFiles([file("1"), file("2")], []);
    s.startExport();
    s.finish({ summary: { done: 1, failed: [], inBytes: 100e6, outBytes: 5e6, cancelled: true }, text: "1 video · 100 MB → 5 MB" });
    expect(s.phase).toBe("configure");
    expect(s.notice).toBe("Cancelled · 1 video · 100 MB → 5 MB saved");
    s.startExport();
    expect(s.notice).toBe("");
  });

  it("export_start_is_claimed_once", () => {
    const s = new AppStore(memStorage());
    s.addFiles([file("1")], []);
    expect(s.claimStart()).toBe(true);
    expect(s.claimStart()).toBe(false);
    s.releaseStart();
    expect(s.claimStart()).toBe(true);
    s.startExport();
    s.releaseStart();
    expect(s.claimStart()).toBe(false); // exporting
  });
});
