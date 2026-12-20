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
  <span class="seg-thumb" style:transform={`translateX(${Math.max(0, choices.findIndex(([v]) => v === codec)) * 100}%)`}></span>
  {#each choices as [value, label] (value)}
    <button
      type="button"
      role="radio"
      aria-checked={codec === value}
      {disabled}
      onclick={() => onchange(value)}>{label}</button
    >
  {/each}
</div>
