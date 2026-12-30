/* The attributes of a control that writes to the host while the host is not reached. The control keeps
   its focus and says why it does nothing; the function behind it refuses the press.

   To be asked by function components only. They draw again by themselves once this changes, which a
   component that skips draws (see drawn-on-change.ts) would miss. */

import { hostReached, NOT_REACHED } from "../host-reached.ts";

export type HostHeld = { "aria-disabled"?: "true"; title?: string };

/* To be spread after the control's own attributes, so that this reason wins. */
export function hostHeld(): HostHeld {
  return hostReached() ? {} : { "aria-disabled": "true", title: NOT_REACHED };
}
