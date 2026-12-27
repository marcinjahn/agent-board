/* What the copy controls of the rows do. */

import { COPIED_MS, copyText } from "./clipboard.ts";
import { rowKeyOf } from "./item-place.ts";
import type { ItemRef } from "./item-place.ts";
import { drawRowValues, drawTogether, setNote } from "./page.tsx";
import { keepPlace } from "./place.ts";
import type { CopyControl } from "./rules/item-rules.ts";
import * as RowStore from "./stores/rows.ts";

/* Copies what one copy control of the row that shows the item `of` stands for. */
export function copyControl(
  of: ItemRef,
  control: CopyControl,
  failure: string,
): void {
  const copied = { row: rowKeyOf(of), key: control.key };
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
function showCopied(copied: { row: string; key: string } | null): void {
  keepPlace(() => {
    RowStore.copied.value = copied;
    drawRowValues();
  });
}
