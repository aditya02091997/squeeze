<script lang="ts">
  import type { Mode } from "$lib/store.svelte";

  let { mode, onchange, disabled = false }: { mode: Mode; onchange: (m: Mode) => void; disabled?: boolean } = $props();
  const choices: [Mode, string][] = [
    ["resolution", "Resolution"],
    ["target", "Target size"],
  ];
</script>

<div class="seg" role="radiogroup" aria-label="Mode">
  {#each choices as [value, label] (value)}
    <button
      type="button"
      role="radio"
      aria-checked={mode === value}
      class={{ on: mode === value }}
      {disabled}
      onclick={() => onchange(value)}>{label}</button
    >
  {/each}
</div>

<style>
  .seg {
    display: flex;
    background: var(--line);
    border-radius: 8px;
    padding: 2px;
  }
  .seg button {
    flex: 1;
    border: none;
    background: transparent;
    padding: 5px 8px;
    border-radius: 6px;
    font-size: 13px;
    color: inherit;
    cursor: pointer;
  }
  .seg button.on {
    background: var(--surface);
    box-shadow: 0 1px 2px rgba(0, 0, 0, 0.15);
    font-weight: 500;
  }
</style>
