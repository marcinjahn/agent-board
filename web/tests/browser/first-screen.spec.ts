import type { Locator, Page } from "@playwright/test";

import { BoardReplies, changeSession } from "./board-replies";
import { rowOf } from "./decisions-view";
import { rectangleOf } from "./support/geometry";
import { expect, test } from "./support/test";
import { useWideFont } from "./support/wide-font";

const DECISION = {
  kind: "decision",
  title: "How long may a member keep a borrowed book?",
  options: [{ label: "Three weeks" }, { label: "Four weeks" }],
  order: 1,
};

const pullRequest = (number: number, title: string, more = {}) => ({
  kind: "pr",
  title,
  url: `https://github.com/example-library/lending-library/pull/${number}`,
  ...more,
});

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;

const header = (page: Page) => page.locator("#session");

/** The elements in the order of the page also stand below one another. */
async function expectBelowOneAnother(parts: Locator): Promise<void> {
  const tops = await parts.evaluateAll((all) =>
    all.map((part) => part.getBoundingClientRect().top),
  );
  expect(tops).toEqual([...tops].sort((one, other) => one - other));
}

test("what is open stands above the initiative, and what is finished below it", async ({
  page,
  sessions,
}) => {
  const { sid } = await sessions.add({
    items: {
      "loan-period": DECISION,
      "renewal-pr": pullRequest(41, "Let members renew a loan online"),
      "barcode-supplier": { kind: "waiting", title: "The barcode labels" },
      "fines-pr": pullRequest(38, "Count the fines per day", { status: "done" }),
      "fine-table": { kind: "action", title: "Confirm the fines", status: "done" },
    },
    initiative: {
      name: "catalogue-migration",
      phases: [{ title: "Member records", status: "in_progress" }],
    },
  });
  await page.goto(`/#${sid}`);

  const headings = page.locator(
    "#main-items :is(.view-name, .view-subject, .group-label)",
  );
  await expect(headings).toHaveText([
    "Items",
    "Needs you",
    "Pull requests, in merge order",
    "Waiting on others",
    "Initiative",
    "catalogue-migration",
    "Closed pull requests",
    "Finished items",
  ]);
  await expectBelowOneAnother(headings);
});

test("a session that works and waits says both, with its decision on the first screen", async ({
  page,
  sessions,
}, { project }) => {
  const { sid } = await sessions.add({
    items: { "loan-period": DECISION },
    turn: {
      state: "working",
      minutes: 2,
      description: "Writing the renewal form",
    },
  });
  const option = rowOf(page, "loan-period").getByRole("button", {
    name: "Three weeks",
  });
  await page.goto(`/#${sid}`);

  await expect(header(page).locator(".state")).toHaveText("Claude is working");
  await expect(header(page).locator(".needs-band")).toHaveText("1 Needs you");
  await expect(header(page)).toContainText("Writing the renewal form");
  await expect(option).toBeInViewport({ ratio: 1 });

  if (project.name === "phone") {
    const upright = page.viewportSize()!;
    await page.setViewportSize({ width: 844, height: 390 });
    await expect(option).toBeInViewport({ ratio: 1 });
    await page.setViewportSize(upright);
    await page.locator("#sessions-switch").click();
  }
  const listed = page.locator(`[id="tab-${sid}"]`);
  await expect(listed.locator(".mark")).toHaveAttribute(
    "title",
    "Claude is working",
  );
  await expect(listed.locator(".needs-band")).toHaveText("1 Needs you");
});

test("the header of a session at your turn has none of Claude's last message", async ({
  page,
  sessions,
}) => {
  const EXCERPT = "The renewal form is ready to be looked at.";
  const { sid, title } = await sessions.add({
    turn: { state: "stopped", minutes: 4 },
  });
  await page.clock.install();
  const replies = await BoardReplies.of(page);
  replies.change((reply) => changeSession(reply, sid, { excerpt: EXCERPT }));
  await page.goto(`/#${sid}`);

  await expect(header(page).locator("h1")).toHaveText(title);
  await expect(header(page).locator(".state")).toHaveText("Your turn");
  await expect(header(page).locator(".since")).toHaveText("4 min ago");
  await expect(header(page).locator(".ago")).toHaveText(/^Updated /);
  await expect(page.locator("body")).not.toContainText(EXCERPT);
});

/** The words of the band stand on one line, and the band cuts nothing of them. */
async function expectWholeBand(band: Locator, message: string): Promise<void> {
  const { lines, cut } = await band.evaluate((element) => {
    const text = document.createRange();
    text.selectNodeContents(element.querySelector(".needs-words")!);
    const words = text.getBoundingClientRect();
    const box = element.getBoundingClientRect();
    return {
      lines: new Set([...text.getClientRects()].map(({ top }) => top)).size,
      cut: Math.max(box.left - words.left, words.right - box.right, 0),
    };
  });
  expect(lines, `lines of the band ${message}`).toBe(1);
  expect(cut, `px cut off the band ${message}`).toBeLessThan(0.5);
}

test("the header is as high with any number of things waiting", async ({
  page,
  sessions,
}, { project }) => {
  const { sid } = await sessions.add({
    turn: { state: "working", minutes: 2, description: "Reading the scans" },
  });
  await page.clock.install();
  const replies = await BoardReplies.of(page);
  await page.goto(`/#${sid}`);
  await expect(header(page).locator(".state")).toBeVisible();
  const band = header(page).locator(".needs-band");

  const show = async (state: string, count: number, age = 0) => {
    const now = await page.evaluate(() => Date.now());
    const items = Array.from({ length: count }, (_, index) => ({
      id: `shelf-${index}`,
      kind: "action",
      title: `Label shelf ${index}`,
      status: "open",
    }));
    replies.change((reply) =>
      changeSession(reply, sid, {
        items,
        needsYou: count,
        derivedState: { state, since: new Date(now - age).toISOString() },
      }),
    );
    await replies.read();
    const shown = band.locator(".count");
    if (count) await expect(shown).toHaveText(String(count));
    else await expect(shown).toHaveCount(0);
  };

  for (const font of ["the page's own font", "a wide font"]) {
    if (font === "a wide font") await useWideFont(page);

    for (const state of ["working", "your_turn"]) {
      const heights: Record<number, number> = {};
      for (const count of [0, 1, 12, 1234]) {
        await show(state, count);
        heights[count] = (await rectangleOf(header(page))).height;
      }
      expect(
        new Set(Object.values(heights)).size,
        `heights by count, ${state} in ${font}: ${JSON.stringify(heights)}`,
      ).toBe(1);
      await expectWholeBand(band, `in ${font}`);
    }

    /* Only the desk's header has the time on the band's line. */
    if (project.name !== "desk") continue;
    const places: Record<string, object> = {};
    for (const [time, age] of [
      ["just now", 0],
      ["59 min ago", 59 * MINUTE],
      ["23 h ago", 23 * HOUR],
      ["120 d ago", 120 * DAY],
    ] as const) {
      await show("working", 1, age);
      await expect(header(page).locator(".since")).toHaveText(time);
      const { height } = await rectangleOf(header(page));
      const { left, top } = await rectangleOf(band);
      places[time] = { height, left, top };
    }
    for (const [time, place] of Object.entries(places))
      expect(place, `the band beside "${time}" in ${font}`).toEqual(places["just now"]);
  }
});
