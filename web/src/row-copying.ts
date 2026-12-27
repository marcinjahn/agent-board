/* What the copy controls of the rows do. */

import { COPIED_MS, copyText } from "./clipboard.ts";
import { drawRowValues, drawTogether, setNote } from "./page.tsx";
import { keepPlace } from "./place.ts";
import type { CopyControl } from "./rules/item-rules.ts";
import * as RowStore from "./stores/rows.ts";

/* Copies what one copy control of a row of session `sid` stands for. */
export function copyControl(
  sid: string,
  control: CopyControl,
  failure: string,
): void {
  const copied = { sid, key: control.key };
  copyText(control.text)
    .then(() => {
      keepPlace(() =>
        drawTogether(() => {
          setNote("");
          showCopied(copied);
        }),
      );
      setTimeout(() => {
        if (RowStore.copied.value === copied) showCopied(null);
      }, COPIED_MS);
    })
    .catch(() => setNote(failure));
}

/* Only the control copied last reads "Copied"; null for none. */
function showCopied(copied: { sid: string; key: string } | null): void {
  keepPlace(() => {
    RowStore.copied.value = copied;
    drawRowValues();
  });
}
