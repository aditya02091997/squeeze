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

<main>
  <header data-tauri-drag-region>Squeeze</header>

  {#if initError}
    <p class="error" role="alert">{initError}</p>
  {/if}

  {#each store.rejected as r, i (i)}
    <p class="rejected">
      <span>{r.name} — {r.reason}</span>
      <button type="button" aria-label="Dismiss" onclick={() => store.dismissRejected(i)}>×</button>
    </p>
  {/each}

  {#if store.phase === "drop"}
    <section class="drop">
      <DropZone {dragOver} onchoose={chooseFiles} />
      {#if adding}<p class="muted">Reading videos…</p>{/if}
    </section>
  {:else}
    <section class="files">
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

    {#if store.phase === "done"}
      <section class="done">
        <p class="summary num">{store.doneText}</p>
        {#if store.exportError}<p class="error">{store.exportError}</p>{/if}
        <div class="row">
          <button type="button" onclick={reveal} disabled={!store.revealPath}>Reveal</button>
          <button type="button" class="primary" onclick={startOver}>Start over</button>
        </div>
      </section>
    {:else}
      <section class="controls">
        <ModeSwitch mode={store.mode} onchange={setMode} disabled={store.phase === "exporting"} />
        <PresetSelect {store} disabled={store.phase === "exporting"} />
        <CodecToggle codec={store.codec} onchange={setCodec} disabled={store.phase === "exporting"} />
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
  :global(:root) {
    --bg: #f5f5f7;
    --surface: #ffffff;
    --text: #1d1d1f;
    --muted: #6e6e73;
    --line: #d9d9de;
    --accent: #0a84ff;
    --accent-soft: rgba(10, 132, 255, 0.08);
    --ok: #248a3d;
    --warn: #b25000;
    --bad: #d70015;
    color-scheme: light dark;
    font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", system-ui, sans-serif;
    font-size: 14px;
    color: var(--text);
    background: var(--bg);
  }
  @media (prefers-color-scheme: dark) {
    :global(:root) {
      --bg: #1e1e20;
      --surface: #3a3a3c;
      --text: #f5f5f7;
      --muted: #98989d;
      --line: #3a3a3e;
      --accent-soft: rgba(10, 132, 255, 0.15);
      --ok: #30d158;
      --warn: #ffb340;
      --bad: #ff6961;
    }
  }
  :global(body) {
    margin: 0;
    background: var(--bg);
    -webkit-user-select: none;
    user-select: none;
  }
  :global(.num) {
    font-variant-numeric: tabular-nums;
  }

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
    height: 28px;
    line-height: 28px;
    text-align: center;
    font-size: 13px;
    font-weight: 600;
    color: var(--muted);
  }
  .drop {
    flex: 1;
    display: flex;
    flex-direction: column;
    justify-content: center;
  }
  .files {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
  }
  .controls {
    flex: none;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .done {
    flex: none;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .summary {
    margin: 0;
    font-size: 15px;
    font-weight: 600;
    text-align: center;
  }
  .row {
    display: flex;
    gap: 8px;
    justify-content: flex-end;
  }
  .row button {
    min-width: 96px;
    padding: 6px 14px;
    font-size: 13px;
  }
  .primary {
    background: var(--accent);
    color: white;
    border: none;
    border-radius: 6px;
    font-weight: 600;
  }
  .error {
    margin: 0;
    font-size: 12px;
    color: var(--bad);
  }
  .muted {
    color: var(--muted);
    font-size: 12px;
    text-align: center;
  }
  .notice {
    margin: 0;
    font-size: 12px;
    color: var(--muted);
    text-align: center;
  }
  .rejected {
    margin: 0;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    font-size: 12px;
    color: var(--warn);
  }
  .rejected span {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .rejected button {
    border: none;
    background: none;
    color: var(--muted);
    cursor: pointer;
    font-size: 14px;
  }
</style>
