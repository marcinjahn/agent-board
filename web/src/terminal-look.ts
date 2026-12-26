/* The open terminal's font and colours, which follow the page's tokens. */

import type { ITheme, Terminal } from "@xterm/xterm";

import { terminalFrame } from "./components/terminal-frame.tsx";
import { cssValue } from "./css-values.ts";
import * as TerminalStore from "./stores/terminal.ts";

/* The names of xterm.js's theme; the token of `brightRed` is --term-bright-red. */
const COLOURS = [
  "black",
  "red",
  "green",
  "yellow",
  "blue",
  "magenta",
  "cyan",
  "white",
  "brightBlack",
  "brightRed",
  "brightGreen",
  "brightYellow",
  "brightBlue",
  "brightMagenta",
  "brightCyan",
  "brightWhite",
] as const satisfies readonly (keyof ITheme)[];

let characters: CanvasRenderingContext2D | null = null;

function measureCharacter(fontSize: number, fontFamily: string): TextMetrics {
  characters ??= document.createElement("canvas").getContext("2d");
  if (!characters) throw new Error("the browser gives no canvas to measure text on");
  characters.font = fontSize + "px " + fontFamily;
  return characters.measureText("W");
}

/* The unrounded width of one terminal cell. xterm.js sizes its cells from this measurement, so
   the width of a character does not depend on how many columns the terminal has, as
   screen.offsetWidth / cols does after rounding. */
export function cellWidth(fontSize: number, fontFamily: string): number {
  return measureCharacter(fontSize, fontFamily).width;
}

function fontSizeNow(): number {
  return parseFloat(cssValue("--term-size"));
}

/* xterm.js takes the line height as a multiple of the font's height, which it rounds up to
   whole device pixels, and rounds the product down to them. */
function lineHeight(fontSize: number, fontFamily: string): number {
  const metrics = measureCharacter(fontSize, fontFamily);
  const font = Math.ceil(
    (metrics.fontBoundingBoxAscent + metrics.fontBoundingBoxDescent) * devicePixelRatio,
  );
  const line = Math.round(parseFloat(cssValue("--term-leading")) * devicePixelRatio);
  /* The half pixel keeps the rounding down from losing a whole one; 1 is the least allowed. */
  return font ? Math.max(1, (line + 0.5) / font) : 1;
}

export function sizeFont(term: Terminal): void {
  const size = fontSizeNow();
  term.options.fontSize = size;
  term.options.lineHeight = lineHeight(size, term.options.fontFamily ?? "");
}

/* Gives the open terminal the font of the window's size, and says what the sides of a terminal's
   frame and one cell take. The size differs between the window sizes, and the line height follows
   the zoom. */
export function sizeTerminalFont(): { frameSides: number; cellWidth: number } {
  const frame = getComputedStyle(terminalFrame());
  const open = TerminalStore.terminal.value;
  if (open) sizeFont(open.term);
  return {
    frameSides:
      parseFloat(frame.borderLeftWidth) +
      parseFloat(frame.borderRightWidth) +
      2 * parseFloat(cssValue("--term-inset")),
    cellWidth: cellWidth(fontSizeNow(), cssValue("--terminal-font")),
  };
}

export function terminalTheme(): ITheme {
  const theme: ITheme = {
    background: cssValue("--term-bg"),
    foreground: cssValue("--term-fg"),
    cursor: cssValue("--term-fg"),
    cursorAccent: cssValue("--term-bg"),
    selectionBackground: cssValue("--term-selection"),
  };
  for (const name of COLOURS) {
    const token = name.replace(/[A-Z]/, (letter) => "-" + letter.toLowerCase());
    theme[name] = cssValue("--term-" + token);
  }
  return theme;
}

function paintTerminal(): void {
  const open = TerminalStore.terminal.value;
  if (open) open.term.options.theme = terminalTheme();
}

/* Follows the system's colours and the page's own choice of them. */
export function followColours(): void {
  matchMedia("(prefers-color-scheme: dark)").addEventListener("change", paintTerminal);
  new MutationObserver(paintTerminal).observe(document.documentElement, {
    attributes: true,
    attributeFilter: ["data-theme"],
  });
}
