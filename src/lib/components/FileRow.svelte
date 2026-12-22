<script lang="ts">
  import type { FileItem } from "$lib/api";
  import type { ItemProgress } from "$lib/store.svelte";
  import { formatBytes, formatDims, formatDuration, formatEta } from "$lib/format";
  import { rise } from "$lib/motion";

  let {
    file,
    progress = null,
    onremove = null,
  }: { file: FileItem; progress?: ItemProgress | null; onremove?: (() => void) | null } = $props();
</script>

<div class="row" in:rise>
  {#if file.thumb}
    <img class="thumb" src={file.thumb} alt="" />
  {:else}
    <div class="thumb empty"></div>
  {/if}
  <div class="body">
    <div class="name" title={file.path}>{file.name}</div>
    <div class="meta num">
      {formatDuration(file.info.durationS)} · {formatDims(file.info.width, file.info.height)} · {formatBytes(file.sizeBytes)}
    </div>
    {#if progress}
      <div class="status num">
        {#if progress.status === "queued"}
          <span class="muted">Waiting</span>
        {:else if progress.status === "running"}
          <progress max="1" value={progress.fraction}></progress>
          <span
            class="muted"
            title={progress.redo ? "The first try came out bigger than the original, so Squeeze is redoing it at the original's size." : undefined}
          >
            {progress.redo ? "Redoing smaller · " : ""}{progress.etaS !== null ? formatEta(progress.etaS) : `${Math.round(progress.fraction * 100)}%`}
          </span>
        {:else if progress.status === "done"}
          <span class="ok">Done · {formatBytes(progress.bytes ?? 0)}</span>
        {:else if progress.status === "failed"}
          <span class="bad" title={progress.reason}>Failed: {progress.reason}</span>
        {:else}
          <span class="muted">Cancelled</span>
        {/if}
      </div>
    {/if}
  </div>
  {#if onremove}
    <button type="button" class="remove" aria-label={`Remove ${file.name}`} onclick={onremove}>
      <svg viewBox="0 0 12 12" width="10" height="10" aria-hidden="true"><path d="M2.5 2.5l7 7m0-7l-7 7" /></svg>
    </button>
  {/if}
</div>

<style>
  .row {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 10px 0;
  }
  .row + :global(.row) {
    box-shadow: inset 0 1px 0 var(--rule);
  }
  .thumb {
    width: 64px;
    height: 40px;
    border-radius: 9px;
    object-fit: cover;
    flex: none;
    background: var(--cap-sunk);
    box-shadow: 0 0 0 0.5px var(--edge), 0 2px 6px -2px var(--shadow-far);
  }
  .body {
    flex: 1;
    min-width: 0;
  }
  .name {
    font-size: 14px;
    font-weight: 600;
    letter-spacing: -0.005em;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .meta {
    margin-top: 1px;
    font-size: 11px;
    color: var(--sec);
  }
  .status {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 11px;
    margin-top: 5px;
  }
  .status progress {
    flex: 1;
  }
  .muted {
    color: var(--sec);
  }
  .ok {
    color: var(--ok);
    font-weight: 500;
  }
  .bad {
    color: var(--bad);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .remove {
    flex: none;
    display: grid;
    place-items: center;
    width: 24px;
    height: 24px;
    margin-right: 4px;
    padding: 0;
    border: none;
    border-radius: 999px;
    background: transparent;
    color: var(--sec);
    cursor: pointer;
    transition: background-color 160ms ease;
  }
  .remove:hover {
    background: var(--cap-sunk);
    color: var(--text);
  }
  .remove path {
    stroke: currentColor;
    stroke-width: 1.6;
    stroke-linecap: round;
    fill: none;
  }
</style>
