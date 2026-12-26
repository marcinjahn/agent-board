/* The one way from the components into `board.js`, which fills it in once at its start. */

import type { View } from "./rules/page-layout.ts";

export type PageScript = {
  /** Draws the page again, at once or as soon as nothing holds a redraw back. */
  requestRedraw(): void;
  /** Draws the page again now. */
  redraw(): void;
  /** Runs a change of heights and keeps what is on screen where it was. */
  keepPlace(change: () => void): void;
  /** Goes on in one of the two views of the selected session, without a redraw. */
  goOnIn(view: View): void;
  /** Gives the open terminal the font of the window's size, and says what the sides of a
      terminal's frame and one cell take. */
  sizeTerminalFont(): { frameSides: number; cellWidth: number };
  /** The columns that fit the open terminal's room, null without a terminal. */
  terminalColumns(): number | null;
  /** Has the terminal follow the room it has, in the next frame. */
  rescaleTerminalSoon(): void;
  /** Tells the open terminal, if any, of a change of a column's width by the user, while which
      it asks for no size. */
  terminalAdjustment: {
    started(): void;
    used(): void;
    ended(widthChanged: boolean): void;
    /** The handle or the terminal goes. */
    cut(): void;
  };
  /** Without a view the one remembered for the session applies. */
  openSession(sid: string, view?: View): void;
  /** Reads the board from the server and draws it; rejects when that fails. */
  readBoard(): Promise<void>;
  /** Opens the session and view that a notification names, or says that the session is gone. */
  openNotified(notice: { sid: string; view: unknown }): void;
  /** Gives the focus to the button that closes the terminal beside the Decisions view. */
  focusTerminalClose(): void;
  /** Shows or hides the ended sessions in the list. */
  toggleEnded(): void;
  /** Goes to the terminal of the session that the start form has just started, unless the form has
      been closed since it was open as `generation`. */
  openStartingSession(started: {
    name: string;
    /** The directory asked for. */
    asked: string;
    warning: string;
    generation: number;
  }): void;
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
