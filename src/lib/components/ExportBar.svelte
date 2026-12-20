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
      <progress max="1" value={overall} aria-label="Overall progress"></progress>
      <span>{Math.round(overall * 100)}%</span>
    </div>
  {/if}
  {#if error}
    <p class="note bad glass" role="alert">{error}</p>
  {/if}
  <div class="actions">
    <label class="switch">
      <input type="checkbox" role="switch" checked={background} onchange={(e) => onbackground(e.currentTarget.checked)} />
      <span>Background</span>
    </label>
    {#if phase === "exporting"}
      <button type="button" class="pill glass" onclick={oncancel}>Cancel</button>
    {:else}
      <button type="button" class="pill primary" disabled={!canExport} onclick={onexport}>Export</button>
    {/if}
  </div>
</div>

<style>
  .bar {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .overall {
    display: flex;
    align-items: center;
    gap: 10px;
    font-size: 12px;
    font-weight: 500;
  }
  .overall progress {
    flex: 1;
    height: 6px;
  }
  .overall span {
    width: 3.2em;
    text-align: right;
  }
  .bar .note {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .actions {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  .actions .pill {
    min-width: 112px;
  }
  .switch {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 13px;
    cursor: pointer;
  }
  /* Native checkbox restyled as a glass switch; it stays a real input with role="switch". */
  .switch input {
    -webkit-appearance: none;
    appearance: none;
    position: relative;
    flex: none;
    width: 34px;
    height: 20px;
    margin: 0;
    border-radius: 999px;
    background: var(--track);
    box-shadow: inset 0 1px 2px var(--shadow-near);
    cursor: pointer;
    transition: background-color var(--dur) ease;
  }
  .switch input::before {
    content: "";
    position: absolute;
    top: 2px;
    left: 2px;
    width: 16px;
    height: 16px;
    border-radius: 999px;
    background: #fff;
    box-shadow: 0 0 0 0.5px rgba(0, 0, 0, 0.08), 0 1px 3px rgba(0, 0, 0, 0.25);
    transition: transform var(--dur) var(--spring);
  }
  .switch input:checked {
    background: var(--accent-fill);
  }
  .switch input:checked::before {
    transform: translateX(14px);
  }
</style>
