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
