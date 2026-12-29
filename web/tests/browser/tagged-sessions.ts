import type { Locator, Page } from "@playwright/test";

import type { startBoard } from "../../../scripts/lib/throwaway-board.mjs";
import type { TestSessions } from "./support/test";

type Board = Awaited<ReturnType<typeof startBoard>>;

export type Tag = "sky" | "teal" | "lime" | "pink" | "purple";

/** The request that sets the tag of a session. */
export const TAG_ROUTE = /\/api\/sessions\/[^/]+\/tag$/;

export async function giveTag(
  board: Board,
  sid: string,
  tag: Tag,
): Promise<void> {
  await board.request(`api/sessions/${sid}/tag`, { tag });
}

/** The colour that a tag has in the page's present look, as the browser computes it. */
export function colourOf(page: Page, tag: Tag): Promise<string> {
  return page.evaluate((word) => {
    const probe = document.createElement("span");
    probe.style.color = `var(--tag-${word})`;
    document.body.append(probe);
    const { color } = getComputedStyle(probe);
    probe.remove();
    return color;
  }, tag);
}

/** The tag edge of a session's button, in CSS px from the upper left corner of what it stands in. */
export function edgeOf(button: Locator) {
  return button.evaluate((element) => {
    const style = getComputedStyle(element, "::before");
    const [left, top, bottom, width, height, radius] = [
      style.left,
      style.top,
      style.bottom,
      style.width,
      style.height,
      style.borderTopLeftRadius,
    ].map(parseFloat);
    return {
      drawn: style.content !== "none",
      colour: style.backgroundColor,
      left,
      top,
      bottom,
      width,
      height,
      radius,
    };
  });
}

/**
 * A board with a session of each tag, a tagged one that waits for the user, one that has ended, and
 * an untagged one with the title and the words of the teal one. The first and the last of those that
 * run are tagged.
 */
export async function addTaggedSessions(board: Board, sessions: TestSessions) {
  const title = "Count the returned books of the winter term";
  const [sky, teal, untagged, lime, pink, purple, counted, ended] =
    await sessions.addAll([
      { updated: 5 },
      { title, updated: 10 },
      { title, updated: 10 },
      { updated: 15 },
      { updated: 20 },
      { updated: 25 },
      {
        updated: 30,
        items: {
          "loan-period": { kind: "decision", title: "How long is a loan?" },
        },
      },
      { updated: 35, ended: true },
    ]);
  const tagged: [string, Tag][] = [
    [sky.sid, "sky"],
    [teal.sid, "teal"],
    [lime.sid, "lime"],
    [pink.sid, "pink"],
    [purple.sid, "purple"],
    [counted.sid, "pink"],
    [ended.sid, "sky"],
  ];
  for (const [sid, tag] of tagged) await giveTag(board, sid, tag);
  return { sky, teal, untagged, lime, pink, purple, counted, ended };
}
