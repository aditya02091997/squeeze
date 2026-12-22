<script lang="ts">
  import { tick } from "svelte";
  import type { Res } from "$lib/api";
  import type { AppStore } from "$lib/store.svelte";
  import { formatBytes, resLabel } from "$lib/format";

  let { store, disabled = false }: { store: AppStore; disabled?: boolean } = $props();

  type Value = Res | number | "custom";
  type Item = { value: Value; label: string; size: string };

  const uid = `preset-${Math.random().toString(36).slice(2, 8)}`;
  let open = $state(false);
  let active = $state(0);
  let trigger = $state<HTMLButtonElement>();
  let list = $state<HTMLUListElement>();
  let root = $state<HTMLDivElement>();

  const count = $derived(store.files.length);
  const sourceBytes = $derived(store.files.reduce((n, f) => n + f.sizeBytes, 0));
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

  function mbText(mb: number): string {
    return `${Number.isInteger(mb) ? mb : mb.toFixed(1)} MB`;
  }

  /** The dropdown reads as a list of sizes: label on the left, the (total) size on the right. */
  const items = $derived.by((): Item[] => {
    const o = store.options;
    if (!o) return [];
    if (store.mode === "resolution") {
      return o.resolutions.map((r) => ({
        value: r.res,
        label: resLabel(r.res),
        size: `~${formatBytes(store.resTotal(r.res).bytes)}`,
      }));
    }
    return [
      ...o.targets.map((t) => ({
        value: t.mb,
        label: mbText(t.mb),
        size: count > 1 ? `≤ ${formatBytes(t.totalBytes)} total` : "",
      })),
      { value: "custom" as const, label: "Custom…", size: "" },
    ];
  });

  const current = $derived<Value | null>(store.mode === "resolution" ? store.res : store.targetMb);
  const currentIndex = $derived(items.findIndex((i) => i.value === current));
  const triggerLabel = $derived(
    store.mode === "resolution"
      ? store.res
        ? resLabel(store.res)
        : "—"
      : store.targetMb === "custom"
        ? "Custom"
        : mbText(store.targetMb),
  );

  /** The selected preset's estimate: the number that leads the window. */
  const readout = $derived.by((): string => {
    if (!store.options) return "";
    if (store.mode === "resolution") return store.res ? `~${formatBytes(store.resTotal(store.res).bytes)}` : "—";
    const t = store.selectedTarget;
    return t ? `≤ ${formatBytes(t.totalBytes)}` : "—";
  });
  const shrinkWarning = $derived(
    store.mode === "resolution" && store.res !== null && store.mayNotShrink(store.resTotal(store.res).bytes),
  );
  const readoutSub = $derived(
    `from ${formatBytes(sourceBytes)}` +
      (count > 1 ? ` · ${count} videos` : "") +
      (shrinkWarning ? " · may not get smaller" : ""),
  );

  function choose(v: Value) {
    if (store.mode === "resolution") store.res = v as Res;
    else store.targetMb = v as number | "custom";
  }

  async function show() {
    if (disabled || !items.length) return;
    active = Math.max(0, currentIndex);
    open = true;
    await tick();
    list?.focus();
  }

  function hide(refocus = true) {
    open = false;
    if (refocus) trigger?.focus();
  }

  function onTriggerKey(e: KeyboardEvent) {
    if (["ArrowDown", "ArrowUp", "Enter", " "].includes(e.key)) {
      e.preventDefault();
      show();
    }
  }

  function onListKey(e: KeyboardEvent) {
    const last = items.length - 1;
    switch (e.key) {
      case "ArrowDown":
        active = Math.min(last, active + 1);
        break;
      case "ArrowUp":
        active = Math.max(0, active - 1);
        break;
      case "Home":
        active = 0;
        break;
      case "End":
        active = last;
        break;
      case "Enter":
      case " ":
        choose(items[active].value);
        hide();
        break;
      case "Escape":
        hide();
        break;
      case "Tab":
        hide(false);
        return;
      default:
        return;
    }
    e.preventDefault();
  }

  $effect(() => {
    if (!open) return;
    const away = (e: PointerEvent) => {
      if (root && !root.contains(e.target as Node)) hide(false);
    };
    window.addEventListener("pointerdown", away, true);
    return () => window.removeEventListener("pointerdown", away, true);
  });

  // Close if the control becomes disabled (export started) or the option set disappears.
  $effect(() => {
    if ((disabled || !items.length) && open) hide(false);
  });

  $effect(() => {
    if (open) list?.querySelector(`#${uid}-${active}`)?.scrollIntoView({ block: "nearest" });
  });
</script>

<div class="preset glass" bind:this={root}>
  <div class="readout" aria-live="polite">
    {#if store.options}
      <span class="size num">{readout}</span>
      <span class="sub num">{readoutSub}</span>
    {:else if store.optionsError}
      <span class="size num pending">Can't estimate sizes</span>
      <span class="sub">{store.optionsError}</span>
    {:else if store.initError}
      <span class="size num pending">Can't estimate sizes</span>
    {:else if !store.ready}
      <span class="size num pending">Getting ready…</span>
    {:else}
      <span class="size num pending">Estimating…</span>
    {/if}
  </div>

  <button
    bind:this={trigger}
    type="button"
    class="trigger"
    aria-haspopup="listbox"
    aria-expanded={open}
    aria-controls={`${uid}-list`}
    aria-label={`${store.mode === "resolution" ? "Resolution" : "Target size per file"}: ${triggerLabel}`}
    disabled={disabled || !store.options}
    onclick={() => (open ? hide() : show())}
    onkeydown={onTriggerKey}
  >
    <span class="num">{store.options ? triggerLabel : "—"}</span>
    <svg viewBox="0 0 12 12" width="10" height="10" aria-hidden="true"><path d="M3 4.5L6 7.5L9 4.5" /></svg>
  </button>

  {#if open}
    <ul
      bind:this={list}
      id={`${uid}-list`}
      class="menu"
      role="listbox"
      tabindex="-1"
      aria-label={store.mode === "resolution" ? "Resolution" : "Target size per file"}
      aria-activedescendant={`${uid}-${active}`}
      onkeydown={onListKey}
    >
      {#each items as item, i (item.value)}
        <!-- Keys are handled once on the listbox (aria-activedescendant), not per option. -->
        <!-- svelte-ignore a11y_click_events_have_key_events -->
        <li
          id={`${uid}-${i}`}
          role="option"
          aria-selected={item.value === current}
          class={{ active: i === active }}
          onpointermove={() => (active = i)}
          onclick={() => {
            choose(item.value);
            hide();
          }}
        >
          <svg class="check" viewBox="0 0 12 12" width="11" height="11" aria-hidden="true"><path d="M2.5 6.5l2.5 2.5 4.5-5.5" /></svg>
          <span class="label num">{item.label}</span>
          <span class="osize num">{item.size}</span>
        </li>
      {/each}
    </ul>
  {/if}
</div>

{#if store.options && store.mode === "target"}
  {#if store.targetMb === "custom"}
    <label class="custom glass">
      <span>Custom size</span>
      <input
        type="number"
        min="0.1"
        step="any"
        inputmode="decimal"
        placeholder="MB"
        bind:value={store.customMb}
        {disabled}
      />
      <span>MB{count > 1 ? " per file" : ""}</span>
    </label>
  {/if}
  {#if warning}
    <p class="note warn glass">{warning}</p>
  {/if}
{/if}

<style>
  .preset {
    position: relative;
    display: flex;
    align-items: center;
    gap: 12px;
    min-height: 64px;
    padding: 8px 8px 8px 18px;
    box-sizing: border-box;
    border-radius: 22px;
  }
  .readout {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  .size {
    font-size: 26px;
    font-weight: 650;
    line-height: 1.1;
    letter-spacing: -0.02em;
  }
  .size.pending {
    font-size: 15px;
    font-weight: 500;
    color: var(--sec);
  }
  .sub {
    margin-top: 2px;
    font-size: 11px;
    color: var(--sec);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .trigger {
    flex: none;
    display: inline-flex;
    align-items: center;
    gap: 8px;
    height: 34px;
    min-width: 108px;
    justify-content: space-between;
    padding: 0 12px 0 16px;
    border: none;
    border-radius: 999px;
    background: var(--cap-hover);
    box-shadow:
      inset 0 1px 0 var(--hl),
      0 0 0 0.5px var(--edge),
      0 1px 3px var(--shadow-near);
    font-size: 13px;
    font-weight: 600;
    cursor: pointer;
    transition: transform var(--dur) var(--spring);
  }
  .trigger:active:not(:disabled) {
    transform: scale(0.97);
  }
  .trigger:disabled {
    cursor: default;
  }
  .trigger path,
  .check path {
    fill: none;
    stroke: currentColor;
    stroke-width: 1.6;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .trigger svg {
    color: var(--sec);
    transition: transform var(--dur) var(--spring);
  }
  .trigger[aria-expanded="true"] svg {
    transform: rotate(180deg);
  }

  /* The lighter glass layer: floats above the panel and blurs what it covers. */
  .menu {
    position: absolute;
    right: 0;
    bottom: calc(100% + 8px);
    z-index: 10;
    min-width: 240px;
    max-height: 260px;
    overflow-y: auto;
    margin: 0;
    padding: 6px;
    list-style: none;
    border-radius: 18px;
    background: var(--pop);
    -webkit-backdrop-filter: blur(24px) saturate(1.8);
    backdrop-filter: blur(24px) saturate(1.8);
    box-shadow:
      inset 0 1px 0 var(--hl),
      0 0 0 0.5px var(--edge),
      0 4px 10px var(--shadow-near),
      0 18px 40px -12px var(--shadow-far);
    transform-origin: 85% 100%;
    animation: pop var(--dur) var(--spring);
  }
  /* Focus lives on the listbox (aria-activedescendant). The active option carries the visible
     focus indicator: a solid 2 px ring in --focus-ring (>= 4.2:1 against the menu in both modes). */
  .menu:focus-visible {
    outline: none;
  }
  @keyframes pop {
    from {
      opacity: 0;
      transform: translateY(6px) scale(0.96);
    }
  }
  li {
    display: grid;
    grid-template-columns: 14px 1fr auto;
    align-items: center;
    gap: 8px;
    height: 32px;
    padding: 0 12px 0 8px;
    border-radius: 10px;
    font-size: 13px;
    cursor: pointer;
  }
  li.active {
    background: var(--cap-sunk);
  }
  .menu:focus li.active {
    box-shadow: inset 0 0 0 2px var(--focus-ring);
  }
  .check {
    visibility: hidden;
    color: var(--text);
  }
  li[aria-selected="true"] .check {
    visibility: visible;
  }
  li[aria-selected="true"] .label {
    font-weight: 600;
  }
  .osize {
    font-weight: 600;
    text-align: right;
  }

  .custom {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 36px;
    padding: 0 6px 0 16px;
    border-radius: 999px;
    font-size: 12px;
    color: var(--sec);
  }
  .custom span:first-child {
    flex: 1;
  }
  .custom input {
    width: 72px;
    height: 26px;
    box-sizing: border-box;
    padding: 0 10px;
    border: none;
    border-radius: 999px;
    background: var(--cap-sunk);
    box-shadow: inset 0 0 0 0.5px var(--edge);
    color: var(--text);
    font-size: 13px;
    font-weight: 600;
    text-align: right;
    font-variant-numeric: tabular-nums;
    caret-color: var(--accent);
    -webkit-user-select: text;
    user-select: text;
  }
  .custom input::placeholder {
    color: var(--sec);
    font-weight: 400;
  }
  .custom span:last-child {
    margin-right: 10px;
  }
</style>
