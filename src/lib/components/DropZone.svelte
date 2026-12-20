<script lang="ts">
  let { dragOver = false, compact = false, onchoose }: { dragOver?: boolean; compact?: boolean; onchoose: () => void } =
    $props();
</script>

<div class={["zone", { over: dragOver, compact }]}>
  {#if compact}
    <span>Drop more videos, or</span>
    <button type="button" class="link" onclick={onchoose}>choose files</button>
  {:else}
    <p class="title">Drop videos here</p>
    <p class="hint">MP4, MOV, M4V, MKV, WEBM, AVI</p>
    <button type="button" onclick={onchoose}>Choose files</button>
  {/if}
</div>

<style>
  .zone {
    border: 2px dashed var(--line);
    border-radius: 12px;
    padding: 40px 16px;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 8px;
    text-align: center;
    transition: border-color 0.15s, background 0.15s;
  }
  .zone.compact {
    flex-direction: row;
    justify-content: center;
    padding: 10px 12px;
    gap: 4px;
    font-size: 12px;
    color: var(--muted);
  }
  .zone.over {
    border-color: var(--accent);
    background: var(--accent-soft);
  }
  .title {
    margin: 0;
    font-size: 17px;
    font-weight: 600;
  }
  .hint {
    margin: 0 0 8px;
    font-size: 12px;
    color: var(--muted);
  }
  .link {
    background: none;
    border: none;
    padding: 0;
    color: var(--accent);
    font-size: inherit;
    cursor: pointer;
  }
</style>
