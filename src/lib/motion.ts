// Spring-like entrance for state changes (~300 ms). Off under the system Reduce Motion setting.
import type { TransitionConfig } from "svelte/transition";

const ZETA = 0.72;
const OMEGA = 6.4;
const OMEGA_D = OMEGA * Math.sqrt(1 - ZETA * ZETA);

/** Damped spring from 0 to 1 over t ∈ [0, 1], with ~4% overshoot. Matches `--spring` in app.css. */
export function spring(t: number): number {
  if (t >= 1) return 1;
  const decay = Math.exp(-ZETA * OMEGA * t);
  return 1 - decay * (Math.cos(OMEGA_D * t) + ((ZETA * OMEGA) / OMEGA_D) * Math.sin(OMEGA_D * t));
}

function reducedMotion(): boolean {
  return typeof matchMedia === "function" && matchMedia("(prefers-reduced-motion: reduce)").matches;
}

/** Fade in while rising a few points and settling from 98% scale. */
export function rise(_node: Element, { delay = 0, y = 8 }: { delay?: number; y?: number } = {}): TransitionConfig {
  if (reducedMotion()) return { duration: 0 };
  return {
    delay,
    duration: 320,
    easing: spring,
    css: (t) => {
      const o = Math.min(1, Math.max(0, t));
      return `opacity:${o};transform:translateY(${(1 - t) * y}px) scale(${0.98 + 0.02 * t})`;
    },
  };
}
