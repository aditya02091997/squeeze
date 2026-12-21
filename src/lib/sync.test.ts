import { describe, expect, it } from "vitest";
import { flushSync } from "svelte";
import { AppStore, type PrefStorage } from "./store.svelte";
import { syncOptions } from "./sync.svelte";
import type { Codec, FileItem, Options } from "./api";

const storage: PrefStorage = { get: async () => undefined, set: async () => {} };

function file(id: string): FileItem {
  return {
    id, path: `/v/${id}.mov`, name: `${id}.mov`, sizeBytes: 100e6, thumb: "",
    info: { width: 1920, height: 1080, rotation: 0, fps: 30, durationS: 60, sizeBytes: 100e6,
      hasAudio: true, hdr: false, videoCodec: "h264", creationTime: null },
  };
}

const opts: Options = {
  resolutions: [{ res: "Original", totalBytes: 90e6 }, { res: "P1080", totalBytes: 30e6 }],
  targets: [{ mb: 20, totalBytes: 20e6, blurry: false, minWatchableMb: null }],
};

const settle = () => new Promise((r) => setTimeout(r, 0));

describe("syncOptions", () => {
  it("files_added_before_init_are_estimated_once_init_resolves", async () => {
    const s = new AppStore(storage);
    const calls: Codec[] = [];
    const stop = syncOptions(s, async (c) => {
      calls.push(c);
      return opts;
    });
    s.addFiles([file("1")], []);
    flushSync();
    await settle();
    expect(calls).toEqual([]); // not initialized: the backend isn't asked
    expect(s.options).toBeNull();

    s.markReady();
    flushSync();
    await settle();
    expect(calls).toEqual(["h264"]);
    expect(s.options).toEqual(opts);
    expect(s.res).toBe("P1080");
    stop();
  });

  it("options_errors_go_to_options_error_not_export_error", async () => {
    const s = new AppStore(storage);
    s.markReady();
    const stop = syncOptions(s, async () => {
      throw "Not initialized";
    });
    s.addFiles([file("1")], []);
    flushSync();
    await settle();
    expect(s.optionsError).toBe("Not initialized");
    expect(s.exportError).toBe("");
    stop();
  });
});
