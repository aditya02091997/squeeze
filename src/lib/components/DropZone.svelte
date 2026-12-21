<script lang="ts">
  let { dragOver = false, compact = false, onchoose }: { dragOver?: boolean; compact?: boolean; onchoose: () => void } =
    $props();
</script>

<div class={["zone", "glass", { over: dragOver, compact }]}>
  {#if compact}
    <span>Drop more videos, or</span>
    <button type="button" class="link" onclick={onchoose}>choose files</button>
  {:else}
    <svg class="glyph" viewBox="0 0 48 48" width="44" height="44" aria-hidden="true">
      <rect x="6" y="10" width="36" height="28" rx="8" />
      <path d="M21 19v10l8.5-5z" class="play" />
    </svg>
    <p class="title">Drop videos here</p>
    <p class="hint">MP4, MOV, M4V, MKV, WEBM, AVI</p>
    <button type="button" class="pill primary" onclick={onchoose}>Choose files</button>
  {/if}
</div>

<style>
  .zone {
    position: relative;
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 6px;
    padding: 32px 16px;
    border-radius: 24px;
    text-align: center;
    transition:
      transform var(--dur) var(--spring),
      box-shadow var(--dur) ease;
  }
  /* Dashed inner rim, drawn on its own layer so it can glow independently. */
  .zone::after {
    content: "";
    position: absolute;
    inset: 8px;
    border: 1.5px dashed var(--rule);
    border-radius: 17px;
    pointer-events: none;
    transition:
      border-color var(--dur) ease,
      inset var(--dur) var(--spring);
  }
  .zone.over {
    transform: scale(1.02);
    box-shadow:
      inset 0 1px 0 var(--hl),
      0 0 0 1.5px var(--accent),
      0 2px 6px var(--shadow-near),
      0 10px 36px -4px var(--accent-glow);
  }
  .zone.over::after {
    border-color: var(--accent);
    border-style: solid;
    inset: 6px;
    border-radius: 19px;
  }
  .glyph {
    margin-bottom: 6px;
    color: var(--sec);
    transition:
      transform var(--dur) var(--spring),
      color var(--dur) ease;
  }
  .over .glyph {
    color: var(--accent);
    transform: translateY(3px);
  }
  .glyph rect {
    fill: none;
    stroke: currentColor;
    stroke-width: 2;
    stroke-linejoin: round;
  }
  .glyph .play {
    fill: currentColor;
    stroke: currentColor;
    stroke-width: 1.5;
    stroke-linejoin: round;
  }
  .title {
    margin: 0;
    font-size: 17px;
    font-weight: 600;
    letter-spacing: -0.01em;
  }
  .hint {
    margin: 0 0 12px;
    font-size: 12px;
    color: var(--sec);
    letter-spacing: 0.01em;
  }

  .zone.compact {
    flex: none;
    flex-direction: row;
    gap: 4px;
    height: 34px;
    padding: 0 14px;
    border-radius: 999px;
    font-size: 12px;
    color: var(--sec);
  }
  .zone.compact::after {
    inset: 4px;
    border-radius: 999px;
  }
  .zone.compact.over {
    transform: scale(1.02);
  }
  .link {
    position: relative;
    z-index: 1;
    background: none;
    border: none;
    padding: 0;
    color: var(--text);
    font-size: inherit;
    font-weight: 600;
    text-decoration: underline;
    text-decoration-color: var(--accent);
    text-decoration-thickness: 1.5px;
    text-underline-offset: 3px;
    cursor: pointer;
  }
</style>
