<script lang="ts">
  import type { FileItem } from "$lib/api";
  import type { ItemProgress } from "$lib/store.svelte";
  import { formatBytes, formatDuration, formatEta } from "$lib/format";

  let {
    file,
    progress = null,
    onremove = null,
  }: { file: FileItem; progress?: ItemProgress | null; onremove?: (() => void) | null } = $props();

  // Display the oriented size (portrait phone clips report rotation 90/270).
  const dims = $derived(
    Math.abs(file.info.rotation) % 180 === 90
      ? `${file.info.height}×${file.info.width}`
      : `${file.info.width}×${file.info.height}`,
  );
</script>

<div class="row">
  {#if file.thumb}
    <img class="thumb" src={file.thumb} alt="" />
  {:else}
    <div class="thumb empty"></div>
  {/if}
  <div class="body">
    <div class="name" title={file.path}>{file.name}</div>
    <div class="meta num">
      {formatDuration(file.info.durationS)} · {dims} · {formatBytes(file.sizeBytes)}
    </div>
    {#if progress}
      <div class="status num">
        {#if progress.status === "queued"}
          <span class="muted">Waiting</span>
        {:else if progress.status === "running"}
          <progress max="1" value={progress.fraction}></progress>
          <span class="muted">{progress.etaS !== null ? formatEta(progress.etaS) : `${Math.round(progress.fraction * 100)}%`}</span>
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
    <button type="button" class="remove" aria-label={`Remove ${file.name}`} onclick={onremove}>×</button>
  {/if}
</div>

<style>
  .row {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 0;
  }
  .row + :global(.row) {
    border-top: 1px solid var(--line);
  }
  .thumb {
    width: 64px;
    height: 40px;
    border-radius: 6px;
    object-fit: cover;
    flex: none;
    background: var(--line);
  }
  .body {
    flex: 1;
    min-width: 0;
  }
  .name {
    font-size: 13px;
    font-weight: 500;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .meta {
    font-size: 11px;
    color: var(--muted);
  }
  .status {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 11px;
    margin-top: 3px;
  }
  .status progress {
    flex: 1;
    height: 4px;
  }
  .muted {
    color: var(--muted);
  }
  .ok {
    color: var(--ok);
  }
  .bad {
    color: var(--bad);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .remove {
    flex: none;
    width: 24px;
    height: 24px;
    border: none;
    border-radius: 12px;
    background: transparent;
    color: var(--muted);
    font-size: 16px;
    line-height: 1;
    cursor: pointer;
  }
  .remove:hover {
    background: var(--line);
  }
</style>
