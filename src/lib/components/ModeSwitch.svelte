<script lang="ts">
  import type { Mode } from "$lib/store.svelte";

  let { mode, onchange, disabled = false }: { mode: Mode; onchange: (m: Mode) => void; disabled?: boolean } = $props();
  const choices: [Mode, string][] = [
    ["resolution", "Resolution"],
    ["target", "Target size"],
  ];
</script>

<div class="seg" role="radiogroup" aria-label="Mode">
  <span class="seg-thumb" style:transform={`translateX(${Math.max(0, choices.findIndex(([v]) => v === mode)) * 100}%)`}></span>
  {#each choices as [value, label] (value)}
    <button
      type="button"
      role="radio"
      aria-checked={mode === value}
      {disabled}
      onclick={() => onchange(value)}>{label}</button
    >
  {/each}
</div>
