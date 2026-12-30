/* The modal dialogs of the page in the order they were opened. The document does not tell that
   order, and only the one opened last and what it holds can take the focus. */

const opened: HTMLDialogElement[] = [];

/** To be called right after `showModal()`. A dialog that has closed since needs no call. */
export function noteModalOpened(dialog: HTMLDialogElement): void {
  const before = opened.indexOf(dialog);
  if (before >= 0) opened.splice(before, 1);
  opened.push(dialog);
}

export function topmostModal(): HTMLDialogElement | null {
  return opened.findLast((dialog) => dialog.open && dialog.isConnected) ?? null;
}
