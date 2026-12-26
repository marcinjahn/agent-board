/* The rows that can keep the page in place, by the keys the lists give them. */

import type { RefObject } from "preact";
import { useLayoutEffect } from "preact/hooks";

const mounted = new Map<string, HTMLElement>();

/* Has the element in `ref` be found by `key` for as long as it is on the page. */
export function useTrackedRow(ref: RefObject<HTMLElement | null>, key: string): void {
  useLayoutEffect(() => {
    const element = ref.current;
    if (!element) return;
    mounted.set(key, element);
    return () => {
      if (mounted.get(key) === element) mounted.delete(key);
    };
  }, [ref, key]);
}

/* The element of the row, null where it is not on the page. */
export function rowElement(key: string): HTMLElement | null {
  return mounted.get(key) ?? null;
}
