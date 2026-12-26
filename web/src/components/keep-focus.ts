/* For a control whose press must not move the focus, or the on-screen keyboard would open or close
   with it. */
export function keepFocus(event: Event): void {
  event.preventDefault();
}
