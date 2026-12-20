<script lang="ts">
  import type { AppStore } from "$lib/store.svelte";
  import { formatBytes, optionLabel, resLabel, targetLabel } from "$lib/format";

  let { store, disabled = false }: { store: AppStore; disabled?: boolean } = $props();

  const count = $derived(store.files.length);
  const selected = $derived(store.mode === "target" ? store.selectedTarget : null);
  // Copy is verbatim from the spec.
  const warning = $derived(
    selected?.blurry
      ? "This will look very blurry." +
          (selected.minWatchableMb !== null
            ? ` The smallest size that keeps it watchable is ~${selected.minWatchableMb} MB.`
            : "")
      : "",
  );
</script>

{#if store.options}
  {#if store.mode === "resolution"}
    <select bind:value={store.res} {disabled} aria-label="Resolution">
      {#each store.options.resolutions as o (o.res)}
        <option value={o.res}>{optionLabel(resLabel(o.res), store.resTotal(o.res).bytes, true)}</option>
      {/each}
    </select>
  {:else}
    <div class="target">
      <select bind:value={store.targetMb} {disabled} aria-label="Target size per file">
        {#each store.options.targets as t (t.mb)}
          <option value={t.mb}>{targetLabel(t.mb, t.totalBytes, count)}</option>
        {/each}
        <option value="custom">Custom…</option>
      </select>
      {#if store.targetMb === "custom"}
        <label class="custom">
          <input type="number" min="0.1" step="any" inputmode="decimal" placeholder="MB" bind:value={store.customMb} {disabled} />
          <span>MB{count > 1 ? " per file" : ""}</span>
        </label>
      {/if}
    </div>
    {#if store.targetMb === "custom" && store.customTarget && count > 1}
      <p class="sub num">≤ {formatBytes(store.customTarget.totalBytes)} total</p>
    {/if}
    {#if warning}
      <p class="warn">{warning}</p>
    {/if}
  {/if}
{:else}
  <select disabled aria-label="Loading options"><option>Estimating…</option></select>
{/if}

<style>
  select {
    width: 100%;
    font-size: 13px;
    padding: 5px 6px;
    font-variant-numeric: tabular-nums;
  }
  .target {
    display: flex;
    gap: 8px;
    align-items: center;
  }
  .target select {
    flex: 1;
  }
  .custom {
    display: flex;
    align-items: center;
    gap: 4px;
    font-size: 12px;
    color: var(--muted);
    white-space: nowrap;
  }
  .custom input {
    width: 64px;
    font-size: 13px;
    padding: 4px 6px;
    font-variant-numeric: tabular-nums;
  }
  .sub {
    margin: 4px 0 0;
    font-size: 11px;
    color: var(--muted);
  }
  .warn {
    margin: 6px 0 0;
    font-size: 12px;
    color: var(--warn);
  }
</style>
