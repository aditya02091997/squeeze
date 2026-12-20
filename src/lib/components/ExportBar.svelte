<script lang="ts">
  let {
    phase,
    background,
    error = "",
    overall = 0,
    canExport = true,
    onbackground,
    onexport,
    oncancel,
  }: {
    phase: "configure" | "exporting";
    background: boolean;
    error?: string;
    overall?: number;
    canExport?: boolean;
    onbackground: (on: boolean) => void;
    onexport: () => void;
    oncancel: () => void;
  } = $props();
</script>

<div class="bar">
  {#if phase === "exporting"}
    <div class="overall num">
      <progress max="1" value={overall}></progress>
      <span>{Math.round(overall * 100)}%</span>
    </div>
  {/if}
  {#if error}
    <p class="error" role="alert">{error}</p>
  {/if}
  <div class="actions">
    <label class="switch">
      <input type="checkbox" role="switch" checked={background} onchange={(e) => onbackground(e.currentTarget.checked)} />
      <span>Background</span>
    </label>
    {#if phase === "exporting"}
      <button type="button" onclick={oncancel}>Cancel</button>
    {:else}
      <button type="button" class="primary" disabled={!canExport} onclick={onexport}>Export</button>
    {/if}
  </div>
</div>

<style>
  .bar {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .overall {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 12px;
  }
  .overall progress {
    flex: 1;
  }
  .overall span {
    width: 3.5em;
    text-align: right;
  }
  .error {
    margin: 0;
    font-size: 12px;
    color: var(--bad);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .actions {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  .switch {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 13px;
  }
  button {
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
  .primary:disabled {
    opacity: 0.5;
  }
</style>
