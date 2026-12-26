/* The one way from the other modules into `board.js`. Nothing goes that way any more. */

export type PageScript = Record<string, never>;

let registered: PageScript | null = null;

export function registerPageScript(script: PageScript): void {
  if (registered) throw new Error("the page script is registered already");
  registered = script;
}

export function pageScript(): PageScript {
  if (!registered) throw new Error("the page script was asked before board.js registered it");
  return registered;
}
