<script lang="ts">
  import { onMount } from "svelte";
  import { getCurrentWebview } from "@tauri-apps/api/webview";
  import { open, save } from "@tauri-apps/plugin-dialog";
  import { revealItemInDir } from "@tauri-apps/plugin-opener";
  import { LazyStore } from "@tauri-apps/plugin-store";
  import { api, events, type Choice, type Codec, type Dest } from "$lib/api";
  import { AppStore, exportTarget, type Mode } from "$lib/store.svelte";
  import DropZone from "$lib/components/DropZone.svelte";
  import FileRow from "$lib/components/FileRow.svelte";
  import ModeSwitch from "$lib/components/ModeSwitch.svelte";
  import PresetSelect from "$lib/components/PresetSelect.svelte";
  import CodecToggle from "$lib/components/CodecToggle.svelte";
  import ExportBar from "$lib/components/ExportBar.svelte";
  import { rise } from "$lib/motion";

  const VIDEO_EXTS = ["mp4", "mov", "m4v", "mkv", "webm", "avi"];
  const DEBOUNCE_MS = 300;

  const prefs = new LazyStore("prefs.json");
  const store = new AppStore({ get: (k) => prefs.get(k), set: (k, v) => prefs.set(k, v) });

  let initError = $state("");
  let dragOver = $state(false);
  let adding = $state(false);

  const filesKey = $derived(store.files.map((f) => f.id).join(","));
  const choice = $derived.by((): Choice | null => {
    if (store.mode === "resolution") return store.res ? { mode: "resolution", value: store.res } : null;
    const mb = store.effectiveTargetMb;
    return mb === null ? null : { mode: "targetMb", value: mb };
  });
  const canExport = $derived(!initError && !adding && !store.starting && !!store.options && choice !== null);

  onMount(() => {
    const unlisteners: (() => void)[] = [];
    let disposed = false;

    store.loadPrefs().catch(() => {});
    api.init().catch((e) => (initError = String(e)));

    Promise.all([
      events.onItem((e) => store.applyItemEvent(e)),
      events.onQueueDone((d) => store.finish(d)),
      events.onRefined((e) => store.applyRefined(e)),
      getCurrentWebview().onDragDropEvent((ev) => {
        const p = ev.payload;
        if (store.phase === "exporting" || store.phase === "done") {
          dragOver = false;
          return;
        }
        if (p.type === "enter" || p.type === "over") dragOver = true;
        else if (p.type === "leave") dragOver = false;
        else {
          dragOver = false;
          addPaths(p.paths);
        }
      }),
    ]).then((fns) => {
      if (disposed) fns.forEach((f) => f());
      else unlisteners.push(...fns);
    });

    return () => {
      disposed = true;
      unlisteners.forEach((f) => f());
    };
  });

  // Instant options for the current files and codec.
  $effect(() => {
    const key = filesKey;
    const codec = store.codec;
    if (!key) return;
    let stale = false;
    api
      .options(codec)
      .then((o) => {
        if (!stale) store.setOptions(o);
      })
      .catch((e) => {
        if (!stale) store.exportError = String(e);
      });
    return () => {
      stale = true;
    };
  });

  // Refined estimate for the selected resolution (debounced). Results arrive as `estimate-refined`.
  $effect(() => {
    const { mode, res, codec, options, stage } = store;
    if (mode !== "resolution" || !res || !options || stage !== "idle") return;
    const t = setTimeout(() => {
      store.requestRefine(res, codec);
      api.refine(res, codec).catch(() => {});
    }, DEBOUNCE_MS);
    return () => clearTimeout(t);
  });

  // Total and blurry status for a custom target (debounced).
  $effect(() => {
    const key = filesKey;
    const codec = store.codec;
    const mb = store.effectiveTargetMb;
    if (store.mode !== "target" || store.targetMb !== "custom" || !key) return;
    if (mb === null) {
      store.customTarget = null;
      return;
    }
    let stale = false;
    const t = setTimeout(() => {
      api
        .targetOption(mb, codec)
        .then((o) => {
          if (!stale) store.customTarget = o;
        })
        .catch(() => {
          if (!stale) store.customTarget = null;
        });
    }, DEBOUNCE_MS);
    return () => {
      stale = true;
      clearTimeout(t);
    };
  });

  async function addPaths(paths: string[]) {
    if (!paths.length) return;
    adding = true;
    store.exportError = "";
    try {
      const r = await api.addPaths(paths);
      store.addFiles(r.added, r.rejected);
    } catch (e) {
      store.addFiles([], [{ name: "Couldn't add files", reason: String(e) }]);
    } finally {
      adding = false;
    }
  }

  async function chooseFiles() {
    const sel = await open({ multiple: true, filters: [{ name: "Videos", extensions: VIDEO_EXTS }] });
    if (!sel) return;
    await addPaths(Array.isArray(sel) ? sel : [sel]);
  }

  async function removeFile(id: string) {
    await api.removeFile(id).catch(() => {});
    store.removeFile(id);
  }

  function setMode(m: Mode) {
    store.setMode(m).catch(() => {});
  }

  function setCodec(c: Codec) {
    store.setCodec(c).catch(() => {});
  }

  function setBackground(on: boolean) {
    store.background = on;
    api.setBackground(on).catch(() => {});
  }

  async function doExport() {
    const c = choice;
    if (!c || !store.claimStart()) return;
    try {
      await runExport(c);
    } finally {
      store.releaseStart();
    }
  }

  async function runExport(c: Choice) {
    store.exportError = "";
    store.notice = "";
    let dest: Dest;
    try {
      if (exportTarget(store.files.length) === "file") {
        const name = await api.suggestedName(c, store.codec);
        const path = await save({ defaultPath: name, filters: [{ name: "MP4 video", extensions: ["mp4"] }] });
        if (!path) return;
        dest = { file: path };
        store.dest = path;
      } else {
        const dir = await open({ directory: true });
        if (!dir || Array.isArray(dir)) return;
        dest = { folder: dir };
        store.dest = dir;
      }
    } catch (e) {
      store.exportError = String(e);
      return;
    }
    store.startExport();
    try {
      await api.export(c, store.codec, dest, store.background);
    } catch (e) {
      store.exportFailed(String(e));
    }
  }

  function cancel() {
    api.cancelExport().catch(() => {});
  }

  async function reveal() {
    const path = store.revealPath;
    if (!path) return;
    try {
      await revealItemInDir(path);
    } catch (e) {
      store.exportError = String(e);
    }
  }

  async function startOver() {
    await api.clearFiles().catch(() => {});
    store.clear();
  }
</script>

<main class={{ busy: store.phase === "exporting" }}>
  <header data-tauri-drag-region>Squeeze</header>

  {#snippet notes()}
    {#if initError}
      <p class="note bad glass" role="alert">{initError}</p>
    {/if}
    {#each store.rejected as r, i (i)}
      <p class="note warn glass rejected" in:rise>
        <span>{r.name} — {r.reason}</span>
        <button type="button" class="dismiss" aria-label="Dismiss" onclick={() => store.dismissRejected(i)}>
          <svg viewBox="0 0 12 12" width="10" height="10" aria-hidden="true"><path d="M2.5 2.5l7 7m0-7l-7 7" /></svg>
        </button>
      </p>
    {/each}
  {/snippet}

  {#if store.phase === "drop"}
    {@render notes()}
    <section class="drop" in:rise>
      <DropZone {dragOver} onchoose={chooseFiles} />
      {#if adding}<p class="reading">Reading videos…</p>{/if}
    </section>
  {:else}
    <!-- Everything above the controls scrolls as one region once the window is short, so the
         settings and the Export row always stay on screen (min window height 420). -->
    <div class="scroll">
      {@render notes()}
      <section class="files glass" in:rise>
        {#each store.files as f (f.id)}
          <FileRow
            file={f}
            progress={store.phase === "configure" ? null : (store.items[f.id] ?? null)}
            onremove={store.phase === "configure" ? () => removeFile(f.id) : null}
          />
        {/each}
      </section>

      {#if store.phase === "configure"}
        <DropZone compact {dragOver} onchoose={chooseFiles} />
        {#if store.notice}<p class="notice num">{store.notice}</p>{/if}
      {/if}
    </div>

    {#if store.phase === "done"}
      <section class="done" in:rise>
        <p class="summary num">{store.doneText}</p>
        {#if store.exportError}<p class="note bad glass">{store.exportError}</p>{/if}
        <div class="row">
          <button type="button" class="pill glass" onclick={reveal} disabled={!store.revealPath}>Reveal</button>
          <button type="button" class="pill primary" onclick={startOver}>Start over</button>
        </div>
      </section>
    {:else}
      <section class="controls" in:rise={{ delay: 40 }}>
        <div class="settings">
          <ModeSwitch mode={store.mode} onchange={setMode} disabled={store.phase === "exporting"} />
          <PresetSelect {store} disabled={store.phase === "exporting"} />
          <CodecToggle codec={store.codec} onchange={setCodec} disabled={store.phase === "exporting"} />
        </div>
        <ExportBar
          phase={store.phase}
          background={store.background}
          error={store.exportError}
          overall={store.overallFraction}
          {canExport}
          onbackground={setBackground}
          onexport={doExport}
          oncancel={cancel}
        />
      </section>
    {/if}
  {/if}
</main>

<style>
  main {
    box-sizing: border-box;
    height: 100vh;
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 0 16px 16px;
  }
  header {
    flex: none;
    height: 30px;
    margin: 0 -16px -4px;
    line-height: 30px;
    text-align: center;
    font-size: 13px;
    font-weight: 600;
    color: var(--sec);
  }
  .drop {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .reading {
    margin: 0;
    font-size: 12px;
    color: var(--sec);
    text-align: center;
  }
  .scroll {
    flex: 1 1 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
    gap: 12px;
    overflow-y: auto;
    overscroll-behavior: contain;
    /* Room for capsule shadows and the drop zone's 1.02 breathe inside the clip. */
    margin: -6px -8px;
    padding: 6px 8px;
  }
  .scroll > :global(*) {
    flex: none;
  }
  .files {
    flex: 1 1 auto;
    min-height: 64px;
    overflow-y: auto;
    border-radius: 18px;
    padding: 2px 6px 2px 12px;
    overscroll-behavior: contain;
  }
  .controls {
    flex: none;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
  .settings {
    display: flex;
    flex-direction: column;
    gap: 10px;
    transition: opacity var(--dur) ease;
  }
  .busy .settings {
    opacity: 0.55;
  }
  .done {
    flex: none;
    display: flex;
    flex-direction: column;
    gap: 14px;
    padding-top: 4px;
  }
  .summary {
    margin: 0;
    font-size: 20px;
    font-weight: 600;
    letter-spacing: -0.01em;
    text-align: center;
  }
  .row {
    display: flex;
    gap: 8px;
    justify-content: flex-end;
  }
  .notice {
    margin: 0;
    font-size: 12px;
    color: var(--sec);
    text-align: center;
  }
  .rejected {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    flex: none;
  }
  .rejected span {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .dismiss {
    flex: none;
    display: grid;
    place-items: center;
    width: 20px;
    height: 20px;
    padding: 0;
    border: none;
    border-radius: 999px;
    background: transparent;
    color: var(--sec);
    cursor: pointer;
  }
  .dismiss:hover {
    background: var(--cap-sunk);
  }
  .dismiss path {
    stroke: currentColor;
    stroke-width: 1.6;
    stroke-linecap: round;
    fill: none;
  }
</style>
