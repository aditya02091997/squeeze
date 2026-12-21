import { defineConfig } from "vitest/config";
import { svelte } from "@sveltejs/vite-plugin-svelte";
import { fileURLToPath } from "node:url";

// Plain Svelte plugin (not SvelteKit) so `.svelte.ts` runes compile under Vitest.
// Compiled and resolved as client code: under the node environment Svelte would
// otherwise use its SSR build, where $effect never runs.
export default defineConfig({
  plugins: [svelte({ dynamicCompileOptions: () => ({ generate: "client" }) })],
  resolve: {
    alias: { $lib: fileURLToPath(new URL("./src/lib", import.meta.url)) },
    conditions: ["browser"],
  },
  test: {
    include: ["src/**/*.test.ts"],
    environment: "node",
  },
});
