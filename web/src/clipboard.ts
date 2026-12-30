/* Puts a text on the clipboard. */

import { topmostModal } from "./modal-stack.ts";

/* How long a control says that it has copied. */
export const COPIED_MS = 2000;

export function copyText(text: string): Promise<void> {
  const written =
    navigator.clipboard && navigator.clipboard.writeText
      ? navigator.clipboard.writeText(text)
      : Promise.reject(new Error("no clipboard API"));
  return written.catch(() => {
    copyBySelection(text);
  });
}

/* `navigator.clipboard` exists only on secure origins, and the board is also opened over
   plain HTTP on a local network; selecting text in a hidden field and copying it works
   there. A modal dialog leaves the rest of the page inert, where nothing can be selected, so the
   field goes into the dialog then. */
function copyBySelection(text: string): void {
  const focused = document.activeElement;
  const field = document.createElement("textarea");
  field.className = "clipboard-buffer";
  field.setAttribute("readonly", "");
  field.setAttribute("aria-hidden", "true");
  field.setAttribute("tabindex", "-1");
  field.textContent = text;
  (topmostModal() ?? document.body).append(field);
  field.select();
  field.setSelectionRange(0, text.length);
  let copied = false;
  try {
    copied = document.execCommand("copy");
  } finally {
    /* Before the field goes, so that the focus event says where the focus comes from. */
    if (focused instanceof HTMLElement || focused instanceof SVGElement)
      focused.focus({ preventScroll: true });
    field.remove();
  }
  if (!copied) throw new Error("copy command refused");
}
