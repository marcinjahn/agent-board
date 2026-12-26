/* The one way from the components into `board.js`, which fills it in once at its start. */

export type PageScript = {
  /** Draws the page again, at once or as soon as nothing holds a redraw back. */
  requestRedraw(): void;
  openSession(sid: string): void;
  /** Shows or hides the ended sessions in the list. */
  toggleEnded(): void;
  pressStartButton(): void;
  /** Folds the keyboard shortcuts where the list of sessions needs their room. */
  foldKeyHints(): void;
};

let registered: PageScript | null = null;

export function registerPageScript(script: PageScript): void {
  if (registered) throw new Error("the page script is registered already");
  registered = script;
}

export function pageScript(): PageScript {
  if (!registered) throw new Error("the page script was asked before board.js registered it");
  return registered;
}
