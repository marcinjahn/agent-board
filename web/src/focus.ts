/* Whether the keys pressed in `target` are its own: it takes text, or steps through its choices. */
export function isTypedIn(
  target: Element | null,
): target is HTMLInputElement | HTMLTextAreaElement | HTMLSelectElement {
  return (
    (target instanceof HTMLInputElement && target.type !== "checkbox") ||
    target instanceof HTMLTextAreaElement ||
    target instanceof HTMLSelectElement
  );
}

/* Focuses `element` unless it is off the page or hidden, and says whether it could. */
export function focusIfSeen(
  element: HTMLElement | null,
  options?: FocusOptions,
): boolean {
  /* An element that is off the page or hidden has no boxes. */
  if (!element?.getClientRects().length) return false;
  element.focus(options);
  return true;
}
