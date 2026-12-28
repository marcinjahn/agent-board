import type { Locator, Page } from "@playwright/test";

import { BoardReplies, changeSession } from "./board-replies";
import { backToList, openPlace } from "./navigation";
import { rowOf } from "./overview";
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

test("what is open stands above what is finished, and the initiative in a place of its own", async ({
  page,
  sessions,
  isMobile,
}) => {
  const { sid } = await sessions.add({
    items: {
      "loan-period": DECISION,
      "renewal-pr": pullRequest(41, "Let members renew a loan online"),
      "barcode-supplier": { kind: "waiting", title: "The barcode labels" },
      "fines-pr": pullRequest(38, "Count the fines per day", {
        status: "done",
      }),
      "fine-table": {
        kind: "action",
        title: "Confirm the fines",
        status: "done",
      },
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
    "Closed pull requests",
    "Finished items",
  ]);
  await expectBelowOneAnother(headings);

  /* The desk shows the initiative beside the terminal; a phone goes to it. */
  if (isMobile) await openPlace(page, "initiative");
  else await page.goto(`/#${sid}/initiative`);
  await expect(page.locator("#main-initiative")).toContainText(
    "catalogue-migration",
  );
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
    await backToList(page);
  }
  const listed = page.locator(`[id="tab-${sid}"]`);
  await expect(listed.locator(".grouped-mark")).toHaveClass(/\bneeds\b/);
  await expect(listed.locator(".grouped-line-words")).toHaveText("1 needs you");
  await expect(listed.locator(".grouped-line-last")).toHaveText(
    "· Claude is working",
  );
  await expect(listed.locator(".count")).toHaveText("1");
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

/* The desk's window leaves the Overview and the Control view 1118 px together. */
for (const { width, split } of [
  { width: 380, split: "0.3399" },
  { width: 466, split: "0.4168" },
])
  test(`the header is as high however long ago its session was updated, in an Overview of ${width} px`, async ({
    page,
    sessions,
  }, { project }) => {
    test.skip(project.name !== "desk", "a phone has no Overview of that width");
    const { sid } = await sessions.add();
    await page.clock.install();
    await page.addInitScript(
      (share) => localStorage.setItem("agent-board.split", share),
      split,
    );
    const replies = await BoardReplies.of(page);
    await page.goto(`/#${sid}`);
    const overview = page.locator("#main-scroll");
    await expect
      .poll(async () => (await rectangleOf(overview)).width)
      .toBe(width);

    const heights: Record<string, number> = {};
    for (const [time, age] of [
      ["just now", 0],
      ["59 min ago", 59 * MINUTE],
      ["23 h ago", 23 * HOUR],
      ["120 d ago", 120 * DAY],
    ] as const) {
      const now = await page.evaluate(() => Date.now());
      replies.change((reply) =>
        changeSession(reply, sid, {
          updatedAt: new Date(now - age).toISOString(),
        }),
      );
      await replies.read();
      await expect(header(page).locator(".ago")).toHaveText(`Updated ${time}`);
      heights[time] = (await rectangleOf(header(page))).height;
    }
    expect(
      new Set(Object.values(heights)).size,
      `heights by age: ${JSON.stringify(heights)}`,
    ).toBe(1);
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
  /* The desk's Overview at 460 px, whatever the terminal's font is: a header of one line, too
     narrow to name the reports beside a state. */
  await page.addInitScript(() =>
    localStorage.setItem("agent-board.split", "0.4115"),
  );
  const replies = await BoardReplies.of(page);
  await page.goto(`/#${sid}`);
  await expect(header(page).locator(".state")).toBeVisible();
  const band = header(page).locator(".needs-band");

  type Waiting = { actions: number; reports: number };
  const NOTHING = { actions: 0, reports: 0 };
  const REPORTS = { actions: 0, reports: 12 };
  const BOTH = { actions: 1, reports: 12 };
  const actionsAlone = [0, 1, 12, 1234].map((actions) => ({
    actions,
    reports: 0,
  }));

  const show = async (
    state: string,
    { actions, reports }: Waiting,
    age = 0,
  ) => {
    const now = await page.evaluate(() => Date.now());
    const items = [
      ...Array.from({ length: actions }, (_, index) => ({
        id: `shelf-${index}`,
        kind: "action",
        title: `Label shelf ${index}`,
        status: "open",
      })),
      ...Array.from({ length: reports }, (_, index) => ({
        id: `note-${index}`,
        kind: "report",
        title: `Note ${index}`,
        body: "Nothing to add.",
        status: "open",
      })),
    ];
    replies.change((reply) =>
      changeSession(reply, sid, {
        items,
        needsYou: actions,
        derivedState: { state, since: new Date(now - age).toISOString() },
      }),
    );
    await replies.read();
    const shown = band.locator(".count");
    const count = actions + reports;
    if (count) await expect(shown).toHaveText(String(count));
    else await expect(shown).toHaveCount(0);
  };

  /* The line is as high as the fill of the state, or the band, that heads it. */
  const expectOneLine = async (message: string) => {
    const line = header(page).locator(".state-line");
    const first = line.locator("> :is(.state, .needs-band)").first();
    expect((await rectangleOf(line)).height, message).toBeCloseTo(
      (await rectangleOf(first)).height,
      0,
    );
  };

  /* Leaves the last of `all` on the page. */
  const expectOneHeight = async (
    state: string,
    all: Waiting[],
    message: string,
    expectForm?: (message: string) => Promise<void>,
  ) => {
    const heights: Record<string, number> = {};
    for (const waiting of all) {
      await show(state, waiting);
      heights[`${waiting.actions}+${waiting.reports}`] = (
        await rectangleOf(header(page))
      ).height;
      await expectForm?.(
        `${state} ${message} with ${waiting.actions}+${waiting.reports}`,
      );
    }
    expect(
      new Set(Object.values(heights)).size,
      `heights by count, ${state} ${message}: ${JSON.stringify(heights)}`,
    ).toBe(1);
    await expectWholeBand(band, message);
  };

  const words = header(page).locator(".needs-words");
  const inBand = header(page).locator(".read-in-band");
  const byTime = header(page).locator(".read-by-time");
  /* A state the page does not know is shown as idle, which has no time. An action makes a session
     at your turn wait for the user. */
  const STATES = ["working", "your_turn", "idle"];
  const wordsWithBoth = (state: string) =>
    state === "your_turn" ? "Waiting for you" : "Needs you";

  for (const font of ["the page's own font", "a wide font"]) {
    if (font === "a wide font") await useWideFont(page);

    for (const state of STATES) {
      /* Idle has no number of actions to vary, and no band with nothing waiting. */
      if (state !== "idle")
        await expectOneHeight(state, actionsAlone, `in ${font}`);
      await expectOneHeight(state, [NOTHING, REPORTS], `in ${font}`);
      await expect(words).toHaveText("To read", { useInnerText: true });
      await expectOneHeight(state, [NOTHING, BOTH], `in ${font}`);
      if (state === "your_turn")
        await expect(words).toHaveText("Waiting for you · 12 to read");
      else if (project.name === "phone") {
        await expect(words).toHaveText("Needs you", { useInnerText: true });
        await expect(byTime).toBeVisible();
        await expect(byTime).toHaveText(
          state === "idle" ? "12 to read" : "· 12 to read",
        );
      }
      if (project.name !== "desk") continue;
      /* The two views side by side leave the header one line, without the room to name the reports
         beside a state. */
      await expectOneHeight(
        state,
        [NOTHING, REPORTS, BOTH],
        `in one line in ${font}`,
        expectOneLine,
      );
      await expect(words).toHaveText(
        state === "your_turn" ? "Waiting for you · 12 to read" : "Needs you",
        { useInnerText: true },
      );
      if (state !== "your_turn") await expect(inBand).toBeHidden();
      await expect(byTime).toBeHidden();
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
      await show("working", { actions: 1, reports: 0 }, age);
      await expect(header(page).locator(".since")).toHaveText(time);
      const { height } = await rectangleOf(header(page));
      const { left, top } = await rectangleOf(band);
      places[time] = { height, left, top };
    }
    for (const [time, place] of Object.entries(places))
      expect(place, `the band beside "${time}" in ${font}`).toEqual(
        places["just now"],
      );
  }

  if (project.name !== "desk") return;
  /* With the Control view closed the Overview is wide, so the header has room to be one line, in
     the wide font still. */
  await page.locator("#terminal-close").click();
  for (const state of STATES) {
    await expectOneHeight(state, [NOTHING, REPORTS, BOTH], "in a wide header");
    await expect(words).toHaveText(`${wordsWithBoth(state)} · 12 to read`, {
      useInnerText: true,
    });
    if (state !== "your_turn") await expect(inBand).toBeVisible();
    await expect(byTime).toBeHidden();
  }
});
