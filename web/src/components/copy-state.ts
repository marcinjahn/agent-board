/* The state of a control that copies a text and says what became of it. */

import { useEffect, useRef, useState } from "preact/hooks";

import { COPIED_MS, copyText } from "../clipboard.ts";

export type CopySaid = "" | "copied" | "failed";

/* Gives what is to be said and the press that copies. "Copied" goes after a while, a failure stays
   until a later press succeeds. */
export function useCopy(text: string): [CopySaid, () => void] {
  const [said, setSaid] = useState<CopySaid>("");
  const timer = useRef<number | undefined>(undefined);
  useEffect(() => () => clearTimeout(timer.current), []);
  const copy = () => {
    clearTimeout(timer.current);
    void copyText(text).then(
      () => {
        /* Of two presses answered one after the other, the later one's time counts. */
        clearTimeout(timer.current);
        setSaid("copied");
        timer.current = window.setTimeout(() => setSaid(""), COPIED_MS);
      },
      () => setSaid("failed"),
    );
  };
  return [said, copy];
}
