/* The frame around the terminal. xterm.js makes what is in it, so it is rendered once and never
   again: its content, height, visibility and drop mark are written by the functions here only. */

import { Component, createRef } from "preact";

import { dragFilesAway, dragFilesOver, dropFiles, pasteIntoTerminal } from "../image-handover.ts";
import { focusTerminal, terminalGainedFocus, terminalLostFocus } from "../terminal.ts";
import { endTerminalTouch, moveTerminalTouch, startTerminalTouch } from "../terminal-pointer.ts";

const element = createRef<HTMLDivElement>();

export function terminalFrame(): HTMLElement {
  if (!element.current) throw new Error("the terminal's frame is not on the page");
  return element.current;
}

/* Puts `content` into the frame in place of what was there; null leaves it empty, without the
   height the last terminal gave it. */
export function fillFrame(content: HTMLElement | null): void {
  const frame = terminalFrame();
  if (content) frame.replaceChildren(content);
  else {
    frame.replaceChildren();
    setFrameHeight("");
  }
}

export function setFrameHeight(height: string): void {
  terminalFrame().style.height = height;
}

export function showFrame(shown: boolean): void {
  terminalFrame().hidden = !shown;
}

/* Marks the frame while files that it takes are dragged over it. */
function markDrop(marked: boolean): void {
  terminalFrame().classList.toggle("drop-target", marked);
}

export class TerminalFrame extends Component {
  override shouldComponentUpdate(): boolean {
    return false;
  }

  override componentDidMount(): void {
    const frame = terminalFrame();
    frame.addEventListener("click", focusTerminal);
    frame.addEventListener("focusin", terminalGainedFocus);
    frame.addEventListener("focusout", terminalLostFocus);
    /* Ahead of xterm.js, which pastes text and stops the event. */
    frame.addEventListener("paste", pasteIntoTerminal, { capture: true });
    frame.addEventListener("dragover", (event) => dragFilesOver(event, markDrop));
    frame.addEventListener("dragleave", (event) => dragFilesAway(event, markDrop));
    frame.addEventListener("drop", (event) => dropFiles(event, "terminal", markDrop));
    frame.addEventListener("touchstart", startTerminalTouch, { passive: true });
    frame.addEventListener("touchmove", moveTerminalTouch, { passive: false });
    frame.addEventListener("touchend", endTerminalTouch);
    frame.addEventListener("touchcancel", endTerminalTouch);
  }

  override render() {
    return <div class="terminal-frame" id="terminal-frame" ref={element}></div>;
  }
}
