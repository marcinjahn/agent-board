/* The page's address, whose hash names the session on screen and its view. */

import type { View } from "./rules/page-layout.ts";
import { STARTING, startingName } from "./server.ts";

export type AddressTarget = { sid: string; view: View };

/* #<sid> is the Decisions view and #<sid>/control the Control view; an encoded sid holds no
   "/", and any other suffix means the Decisions view. #starting:<name> is a starting session. */
export function hashTarget(): AddressTarget {
  const raw = location.hash.replace(/^#/, "");
  if (raw.startsWith(STARTING))
    return {
      sid: STARTING + decodeURIComponent(raw.slice(STARTING.length)),
      view: "control",
    };
  const slash = raw.indexOf("/");
  return {
    sid: decodeURIComponent(slash < 0 ? raw : raw.slice(0, slash)),
    view: slash >= 0 && raw.slice(slash + 1) === "control" ? "control" : "decisions",
  };
}

/* Names what is shown in the address, without an entry in the history. */
export function showFragment(sid: string, view: View): void {
  const name = startingName(sid);
  const fragment =
    name === null
      ? encodeURIComponent(sid) + (view === "control" ? "/control" : "")
      : STARTING + encodeURIComponent(name);
  try {
    history.replaceState(null, "", "#" + fragment);
  } catch (e) {}
}
