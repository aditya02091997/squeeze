<script lang="ts">
  import type { Codec } from "$lib/api";

  let { codec, onchange, disabled = false }: { codec: Codec; onchange: (c: Codec) => void; disabled?: boolean } =
    $props();
  const choices: [Codec, string][] = [
    ["h264", "Compatible (H.264)"],
    ["hevc", "Smaller (HEVC)"],
  ];
</script>

<div class="seg" role="radiogroup" aria-label="Codec">
  {#each choices as [value, label] (value)}
    <button
      type="button"
      role="radio"
      aria-checked={codec === value}
      class={{ on: codec === value }}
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
    font-size: 12px;
    color: inherit;
    cursor: pointer;
  }
  .seg button.on {
    background: var(--surface);
    box-shadow: 0 1px 2px rgba(0, 0, 0, 0.15);
    font-weight: 500;
  }
</style>
