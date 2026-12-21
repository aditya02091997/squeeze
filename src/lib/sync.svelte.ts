// Keeps `store.options` in step with the file set and codec. Lives outside the page so
// Vitest can drive it; the page passes `api.options`.
import type { Codec, Options } from "./api";
import type { AppStore } from "./store.svelte";

/** Starts the sync; returns a function that stops it. */
export function syncOptions(store: AppStore, fetchOptions: (codec: Codec) => Promise<Options>): () => void {
  return $effect.root(() => {
    $effect(() => {
      // The backend answers "Not initialized" until `init` resolves, so wait for it.
      if (!store.ready) return;
      const key = store.files.map((f) => f.id).join(",");
      const codec = store.codec;
      if (!key) return;
      let stale = false;
      fetchOptions(codec)
        .then((o) => {
          if (!stale) store.setOptions(o);
        })
        .catch((e) => {
          if (!stale) store.optionsError = String(e);
        });
      return () => {
        stale = true;
      };
    });
  });
}
