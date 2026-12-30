import type { Page } from "@playwright/test";

/** One cell of the page's terminal at its own text size, and the width its frame leaves the
 * terminal, in CSS pixels. */
export function terminalMeasures(
  page: Page,
): Promise<{ cell: number; room: number }> {
  return page.locator("#terminal-frame").evaluate((frame) => {
    const tokens = getComputedStyle(document.documentElement);
    const canvas = document.createElement("canvas").getContext("2d")!;
    canvas.font = `${tokens.getPropertyValue("--term-size").trim()} ${tokens.getPropertyValue("--terminal-font").trim()}`;
    const { paddingLeft, paddingRight } = getComputedStyle(frame);
    return {
      cell: canvas.measureText("W").width,
      room:
        frame.clientWidth - parseFloat(paddingLeft) - parseFloat(paddingRight),
    };
  });
}

/** The columns the terminal's frame holds at the terminal's own text size. */
export async function columnsThatFit(page: Page): Promise<number> {
  const { cell, room } = await terminalMeasures(page);
  let columns = Math.floor(room / cell) + 1;
  while (Math.round(columns * cell) > room) columns -= 1;
  return columns;
}

/** The width the terminal's columns take at their own size, the width they are shown at, and how
 * far that reaches past its frame. */
export function drawnTerminal(
  page: Page,
): Promise<{ own: number; shown: number; past: number }> {
  return page.locator("#terminal-frame").evaluate((frame) => {
    const screen = frame.querySelector<HTMLElement>(".xterm-screen")!;
    const shown = screen.getBoundingClientRect();
    const around = frame.getBoundingClientRect();
    return {
      own: screen.offsetWidth,
      shown: shown.width,
      past: Math.max(around.left - shown.left, shown.right - around.right),
    };
  });
}
