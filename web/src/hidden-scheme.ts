/* Holds the page's colours, light or dark, while the board stands hidden as an app of its own. */

import { freeScheme, holdScheme } from "./appearance.ts";

function standalone(): boolean {
  return (
    matchMedia("(display-mode: standalone)").matches ||
    (navigator as Navigator & { standalone?: boolean }).standalone === true
  );
}

export function followHiding(): void {
  document.addEventListener("visibilitychange", () => {
    if (!document.hidden) {
      freeScheme();
    } else if (standalone()) {
      /* The system switches the scheme of an app in the background while it takes its pictures of
         it, and the page would follow. */
      const dark = matchMedia("(prefers-color-scheme: dark)").matches;
      holdScheme(dark ? "dark" : "light");
    }
  });
}
