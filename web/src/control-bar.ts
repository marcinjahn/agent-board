/* Where the Control bar stands and whether it is open as the session menu. What is in it belongs to
   `board.js`. */

function controlBar(): HTMLElement {
  const element = document.getElementById("control-bar");
  if (!element) throw new Error("the Control bar is not on the page");
  return element;
}

/* Under the phone's bar it is the session menu, in either view; with `phoneBar` null it heads the
   Control view. It stays the same element, a child of the one or the other. */
export function placeControlBar(phoneBar: HTMLElement | null): void {
  const controls = controlBar();
  const inControlView = !!controls.closest("#control");
  if (inControlView === !phoneBar) return;
  const focused = document.activeElement;
  if (phoneBar) phoneBar.append(controls);
  else document.getElementById("terminal-frame")?.before(controls);
  /* An element that is moved loses the focus. */
  if (focused instanceof HTMLElement && controls.contains(focused))
    focused.focus({ preventScroll: true });
}

export function markMenuOpen(open: boolean): void {
  controlBar().classList.toggle("open", open);
}

export function isInControlBar(target: Node): boolean {
  return controlBar().contains(target);
}
