/* What the sheet of a task or phase says of the work done for it. The plan is the board's; what was
   done and changed comes from answers made here. */

import type { Locator, Page } from "@playwright/test";

import type {
  PhaseChanges,
  TaskChangesAnswer,
  TaskTimeline,
  TimelineLine,
} from "../../src/payloads";
import phaseAgents from "../fixtures/payloads/phase-agents";
import offTimeline from "../fixtures/payloads/task-timeline-off";
import timelineSample from "../fixtures/payloads/task-timeline";
import {
  expectNoSidewaysScrolling,
  factOf,
  openPlan,
  openStep,
  stepRow,
} from "./initiative";
import { openedSheet, poll } from "./overview";
import { amberParts } from "./support/amber";
import { rectangleOf, scrollOf } from "./support/geometry";
import { expect, test } from "./support/test";
import type { Session } from "../../../scripts/lib/throwaway-board.mjs";

const minutesAgo = (minutes: number) =>
  new Date(Date.now() - minutes * 60000).toISOString();

/** One phase in work, with its second task in work. */
function plan(): NonNullable<Session["initiative"]> {
  return {
    name: "card-catalogue",
    phases: [
      {
        title: "Card index",
        status: "in_progress",
        startedAt: minutesAgo(40),
        tasks: [
          { id: 1, title: "Add the index", status: "completed" },
          {
            id: 2,
            title: "Add settings",
            status: "in_progress",
            startedAt: minutesAgo(30),
          },
        ],
      },
    ],
  };
}

/** Answers every question about what was done for a task or phase, and keeps what was asked. */
async function answerStepWork(
  page: Page,
  answer: (asked: URL) => object,
): Promise<string[]> {
  const asked: string[] = [];
  await page.route(/\/initiative\/phases\//, async (route) => {
    const url = new URL(route.request().url());
    asked.push(url.pathname.split("/initiative/phases/")[1] + url.search);
    await route.fulfill({ json: answer(url) });
  });
  return asked;
}

/** `count` calls, each with a text of its own. */
function calls(verb: string, hour: string, count: number): TimelineLine[] {
  return Array.from({ length: count }, (_, index) => {
    const number = String(index + 1).padStart(2, "0");
    return {
      kind: "call",
      at: `2026-03-02T${hour}:${number}:00.000Z`,
      text: `${verb} card ${number}`,
      marks: [],
    };
  });
}

/** How far above its end a box is scrolled. */
async function fromFoot(box: Locator): Promise<number> {
  const { top, height, visibleHeight } = await scrollOf(box);
  return height - top - visibleHeight;
}

/** How far below the top of the box the line stands. */
async function placeIn(box: Locator, line: Locator): Promise<number> {
  return (await rectangleOf(line)).top - (await rectangleOf(box)).top;
}

/** Scrolls the box, and nothing around it, by `top` px. */
const scrollBoxBy = (box: Locator, top: number) =>
  box.evaluate(
    (element, top) => element.scrollBy({ top, behavior: "instant" }),
    top,
  );

test("a task in work shows its timeline at the foot, keeps the reader's place in it, and asks for changes only when they are unfolded", async ({
  page,
  sessions,
}) => {
  const secret = "PASSWORD=correct-horse-battery-staple";
  const longLine = `+const drawers = "${"drawer-".repeat(80)}";`;
  const made = calls("filed", "08", 20);
  const newest: TaskTimeline = {
    ...timelineSample,
    stamp: "stamp-1",
    lines: [...made, ...timelineSample.lines],
    earlier: "cursor-1",
    lastEventAt: minutesAgo(5),
    waitsOn: { kind: "permission", since: minutesAgo(1), tool: "Bash" },
  };
  const older: TaskTimeline = {
    ...newest,
    lines: calls("shelved", "07", 8),
    earlier: null,
  };
  const oneMore: TaskTimeline = {
    ...newest,
    stamp: "stamp-2",
    lines: [...newest.lines, ...calls("sorted", "10", 1)],
  };
  /* Lines leave at the start as others come at the end. */
  const moved: TaskTimeline = {
    ...newest,
    stamp: "stamp-3",
    lines: [...oneMore.lines.slice(3), ...calls("stamped", "11", 1)],
  };
  const changes: TaskChangesAnswer = {
    changes: {
      files: [
        {
          path: "src/long.ts",
          change: "modified",
          added: 1,
          removed: 0,
          diff: { state: "shown", text: `@@ -1 +1,2 @@\n one\n${longLine}\n` },
        },
        {
          path: ".env",
          change: "modified",
          diff: { state: "notShown", reason: "denied", text: secret },
        },
      ],
      moreFiles: 0,
      sum: { files: 2, added: 1, removed: 0, uncounted: 1 },
      from: "workingFiles",
    },
  };
  let told = newest;
  const asked = await answerStepWork(page, (url) => {
    if (url.pathname.endsWith("/changes")) return changes;
    return url.searchParams.has("before") ? older : told;
  });
  const changesAsked = () =>
    asked.filter((what) => what.includes("/changes")).length;
  const { sid } = await sessions.add({ initiative: plan() });
  await page.clock.install();
  await openPlan(page, sid);
  await openStep(page, stepRow(page, 1, 2));

  const sheet = openedSheet(page);
  const box = sheet.getByRole("region", { name: "Timeline" });
  const line = (text: string) =>
    box.getByRole("listitem").filter({ hasText: text });
  await expect(line("filed card 20")).toHaveCount(1);
  expect((await scrollOf(sheet.locator(".pane-body"))).top).toBe(0);
  expect((await scrollOf(box)).top).toBeGreaterThan(0);
  expect(await fromFoot(box)).toBeLessThan(2);
  await expect(factOf(page, "Last heard")).toHaveText("5 min ago");

  told = oneMore;
  await page.clock.fastForward("00:10");
  await expect(line("sorted card 01")).toHaveCount(1);
  expect(await fromFoot(box)).toBeLessThan(2);

  const read = line("filed card 10");
  await scrollBoxBy(box, await placeIn(box, read));
  const readAt = await placeIn(box, read);
  told = moved;
  await page.clock.fastForward("00:10");
  await expect(line("stamped card 01")).toHaveCount(1);
  expect(Math.abs((await placeIn(box, read)) - readAt)).toBeLessThanOrEqual(1);

  const heading = sheet.getByRole("heading", { name: /^Changes/ });
  /* The lines before these may hold edits of other files. */
  await expect(heading).not.toContainText("edited");
  await scrollBoxBy(box, -(await scrollOf(box)).top);
  const first = line("filed card 04");
  const firstAt = await placeIn(box, first);
  const earlier = box.getByRole("button", { name: "Earlier" });
  await earlier.click();
  await expect(line("shelved card 08")).toHaveCount(1);
  await expect(earlier).toHaveCount(0);
  await expect(box).toBeFocused();
  expect(Math.abs((await placeIn(box, first)) - firstAt)).toBeLessThanOrEqual(
    1,
  );

  await expect(heading).toContainText("edited 2 files so far");
  expect(changesAsked()).toBe(0);
  await sheet.getByRole("button", { name: "Changes", exact: true }).click();
  await expect(heading).toContainText("2 changed");
  await expect(heading).not.toContainText("edited");

  await sheet.getByRole("button", { name: /src\/long\.ts/ }).click();
  const diff = sheet.getByRole("region", { name: "Diff of src/long.ts" });
  await expect(diff).toContainText("drawer-drawer-");
  const { width, visibleWidth } = await scrollOf(diff);
  expect(width).toBeGreaterThan(visibleWidth);
  const body = await scrollOf(sheet.locator(".pane-body"));
  expect(body.width).toBeLessThanOrEqual(body.visibleWidth);
  await expectNoSidewaysScrolling(page);

  await expect(
    sheet.getByRole("listitem").filter({ hasText: ".env" }),
  ).toContainText("not shown");
  await expect(sheet.getByRole("button", { name: /\.env/ })).toHaveCount(0);
  await expect(sheet).not.toContainText("denied");
  expect(await page.content()).not.toContain(secret);

  expect(await amberParts(sheet)).toEqual([
    "a permission in the terminal: Bash",
  ]);

  await page.clock.fastForward("01:00");
  await poll(page);
  await expect(factOf(page, "Last heard")).toHaveText("6 min ago");
  expect(changesAsked()).toBe(1);
});

test(
  "with task activity switched off no changes are asked for, and a page out of sight asks for no timeline",
  { tag: "@any-size" },
  async ({ page, sessions }) => {
    const told: TaskTimeline = offTimeline;
    const asked = await answerStepWork(page, () => told);
    const timelinesAsked = () =>
      asked.filter((what) => what.endsWith("/timeline")).length;
    const setHidden = (hidden: boolean) =>
      page.evaluate((hidden) => {
        Object.defineProperty(document, "hidden", {
          configurable: true,
          get: () => hidden,
        });
        document.dispatchEvent(new Event("visibilitychange"));
      }, hidden);
    const { sid } = await sessions.add({ initiative: plan() });
    await page.clock.install();
    await openPlan(page, sid);
    await openStep(page, stepRow(page, 1, 2));

    const sheet = openedSheet(page);
    await expect(sheet).toContainText(
      "Switched off in the board's configuration.",
    );
    await expect(
      sheet.getByRole("button", { name: "Changes", exact: true }),
    ).toHaveCount(0);
    expect(timelinesAsked()).toBe(1);

    await setHidden(true);
    await page.clock.fastForward("00:30");
    expect(timelinesAsked()).toBe(1);
    await setHidden(false);
    await expect.poll(timelinesAsked).toBe(2);
    expect(asked.filter((what) => what.includes("/changes"))).toEqual([]);
  },
);

test(
  "a phase's changes show by task what each commit changed, without asking again",
  { tag: "@any-size" },
  async ({ page, sessions }) => {
    const repository = "https://github.com/example-library/lending-library";
    const compareUrl = `${repository}/compare/0123456...89abcde`;
    const commits = [
      { task: "1", title: "Add the index", hash: "1a2b3c4d".repeat(5) },
      { task: "2", title: "Add settings", hash: "5e6f7a8b".repeat(5) },
    ];
    const counts = { added: 1, removed: 0 };
    const file = { path: "src/a.rs", change: "modified", ...counts } as const;
    const sum = { files: 1, ...counts, uncounted: 0 };
    const changes: PhaseChanges = {
      files: [{ ...file, diff: { state: "onRequest" } }],
      moreFiles: 0,
      sum,
      endsAt: "Task 2: Add settings",
      compareUrl,
      tasks: commits.map(({ task, title, hash }) => ({
        task,
        subject: `Task ${task}: ${title}`,
        url: `${repository}/commit/${hash}`,
        files: [{ ...file, diff: { state: "onRequest" } }],
        moreFiles: 0,
        sum,
      })),
    };
    const asked = await answerStepWork(page, (url) => {
      if (url.pathname.endsWith("/agents")) return phaseAgents;
      if (url.pathname.endsWith("/changes")) return { changes };
      const task = url.searchParams.get("task");
      const text = `@@ -1 +1,2 @@\n one\n+added by task ${task}\n`;
      return { file: { ...file, diff: { state: "shown", text } } };
    });
    const listsAsked = () =>
      asked.filter((what) => what.endsWith("/changes")).length;
    const { sid } = await sessions.add({ initiative: plan() });
    await openPlan(page, sid);
    await openStep(page, stepRow(page, 1));

    const sheet = openedSheet(page);
    await sheet.getByRole("button", { name: "Changes", exact: true }).click();
    await expect(
      sheet.getByRole("link", { name: "Compare on GitHub" }),
    ).toHaveAttribute("href", compareUrl);
    await sheet.getByLabel("By task").check();
    for (const { task, title, hash } of commits)
      await expect(
        sheet.getByRole("link", { name: `Task ${task} · ${title}` }),
      ).toHaveAttribute("href", `${repository}/commit/${hash}`);
    expect(listsAsked()).toBe(1);

    const files = sheet.getByRole("button", { name: /src\/a\.rs/ });
    await expect(files).toHaveCount(2);
    await files.nth(0).click();
    await files.nth(1).click();
    const diffs = sheet.getByRole("region", { name: "Diff of src/a.rs" });
    await expect(diffs).toHaveText([/added by task 1/, /added by task 2/]);
    expect(listsAsked()).toBe(1);
  },
);
