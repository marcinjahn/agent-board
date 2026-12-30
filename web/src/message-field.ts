/* The height of the field of a message box: one line, unless its bounds let it grow. */

import type { MessageBoxElements } from "./components/message-box.tsx";

export type GrowingBounds = {
  /** While it has the focus or holds text, or with the focus only. Undefined counts as the latter. */
  grows: "focus-or-text" | "focus" | undefined;
  /** What it gets of the height it asks for. Called while the field is one line high. Absent where
      nothing limits it. */
  limit?: (wanted: number) => number;
};

export function fitMessageField(
  { field }: MessageBoxElements,
  { grows, limit }: GrowingBounds,
): void {
  const focused = document.activeElement === field;
  field.style.height = "";
  if (!focused && !(grows === "focus-or-text" && field.value !== "")) return;
  /* Out of sight it has no height to measure. */
  if (!field.offsetHeight) return;
  field.style.height = "auto";
  const borders = field.offsetHeight - field.clientHeight;
  const wanted = field.scrollHeight + borders;
  field.style.height = (limit ? limit(wanted) : wanted) + "px";
  if (limit && focused) revealCaret(field);
}

/* A browser scrolls a field to its caret at a key typed, but not when the field gets lower or
   narrower. A copy holding the text as far as the end of the caret's word ends with the caret's
   line. */
function revealCaret(field: HTMLTextAreaElement): void {
  if (field.scrollHeight <= field.clientHeight) return;
  const caret = field.selectionEnd;
  const copy = document.createElement("textarea");
  copy.className = "field";
  copy.rows = 1;
  copy.setAttribute("aria-hidden", "true");
  Object.assign(copy.style, {
    position: "absolute",
    visibility: "hidden",
    overflow: "hidden",
    width: field.clientWidth + 2 * field.clientLeft + "px",
    height: "0",
    minHeight: "0",
  });
  const restOfWord = /^\S*/.exec(field.value.slice(caret))?.[0] ?? "";
  copy.value = field.value.slice(0, caret) + restOfWord;
  field.after(copy);
  const style = getComputedStyle(copy);
  const bottom = copy.scrollHeight;
  const top =
    bottom - parseFloat(style.paddingBottom) - parseFloat(style.lineHeight);
  copy.remove();
  field.scrollTop = Math.max(
    Math.min(field.scrollTop, top),
    bottom - field.clientHeight,
  );
}
