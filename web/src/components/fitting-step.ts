/* Lets a part say less where its room is too narrow for all it says. */

import type { RefObject } from "preact";
import { useLayoutEffect } from "preact/hooks";

/**
 * Sets `data-step` of `face` to the first of `steps` with which it is not wider than `holder`, and
 * else to the last, for the style to leave parts of the face out. `holder` must take its width from
 * around it and not from its face. `kept` is a part of the face that no step changes, whose size
 * follows the font.
 */
export function useFittingStep(
  holder: RefObject<HTMLElement | null>,
  face: RefObject<HTMLElement | null>,
  kept: RefObject<HTMLElement | null>,
  steps: readonly string[],
): void {
  const fit = () => {
    if (!holder.current || !face.current) return;
    for (const step of steps) {
      face.current.dataset.step = step;
      const { width } = face.current.getBoundingClientRect();
      /* The width of the room is in whole px. */
      if (width <= holder.current.clientWidth + 0.5) return;
    }
  };
  useLayoutEffect(fit);
  useLayoutEffect(() => {
    /* Neither of the two changes its size with the step, so this never calls itself again. */
    const observer = new ResizeObserver(fit);
    for (const { current } of [holder, kept])
      if (current) observer.observe(current);
    return () => observer.disconnect();
  }, []);
}
