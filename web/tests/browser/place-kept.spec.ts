import type { Locator, Page } from "@playwright/test";

import { BoardReplies, changeSession } from "./board-replies";
import { listsScroller, poll, rowOf, scrollRowTo, shelves } from "./overview";
import { rectangleOf, scrollOf } from "./support/geometry";
import { expect, test, type TestSessions } from "./support/test";

const LAYOUTS = [
  { layout: "beside the Control view", project: "desk", closed: false },
  { layout: "with the Control view closed", project: "desk", closed: true },
  { layout: "on a phone", project: "phone", closed: false },
];

for (const { layout, project, closed } of LAYOUTS)
  for (const anchoring of [true, false])
    test(`the row being read stays in place while rows above it change, ${layout}, ${
      anchoring ? "with" : "without"
    } the browser's scroll anchoring`, async ({
      page,
      board,
      sessions,
    }, testInfo) => {
      test.skip(testInfo.project.name !== project, `the layout of ${project}`);
      const { sid } = await sessions.add({ items: shelves() });
      const change = (id: string, item: object) =>
        board.cli("item", "--session", sid, id, JSON.stringify(item));
      await page.clock.install();
      await page.goto(`/#${sid}`);
      if (closed) await page.locator("#terminal-close").click();
      if (project === "desk")
        await expect(page.locator("#control")).toBeVisible({
          visible: !closed,
        });
      if (!anchoring)
        await page.addStyleTag({ content: "* { overflow-anchor: none }" });
      const read = rowOf(page, "shelf-10");
      await scrollRowTo(listsScroller(page, project), read, 250);
      const { top } = await rectangleOf(read);
      const element = await read.elementHandle();
      const stays = async (after: string) => {
        await expect
          .poll(async () => Math.abs((await rectangleOf(read)).top - top), {
            message: `how far the row is from its place after ${after}`,
          })
          .toBeLessThanOrEqual(1);
        expect(
          await read.evaluate((now, before) => now === before, element),
          `the row keeps its element after ${after}`,
        ).toBe(true);
      };

      await change("new-shelf", {
        kind: "action",
        title: "Clear the shelf by the door",
        why: "Three boxes stand in front of it.",
        order: 1,
      });
      await poll(page);
      await expect(rowOf(page, "new-shelf")).toHaveCount(1);
      await expect(read.locator(".ord")).toHaveText("11");
      await stays("a row was added above");

      const longer = "Two of the labels have the wrong colour.\n".repeat(6);
      await change("shelf-02", { why: longer });
      await poll(page);
      await expect(rowOf(page, "shelf-02")).toContainText("the wrong colour");
      await stays("a row above became higher");

      await change("shelf-03", { status: "dropped" });
      await poll(page);
      await expect(read.locator(".ord")).toHaveText("10");
      await stays("a row above was removed");
    });

test("at the very top of the page new rows push the others down", async ({
  page,
  board,
  sessions,
}, testInfo) => {
  const { sid } = await sessions.add({ items: shelves() });
  await page.clock.install();
  await page.goto(`/#${sid}`);
  const first = rowOf(page, "shelf-01");
  const { top } = await rectangleOf(first);

  await board.cli(
    "item",
    "--session",
    sid,
    "new-shelf",
    JSON.stringify({ kind: "action", title: "Clear the door", order: 1 }),
  );
  await poll(page);

  const added = rowOf(page, "new-shelf");
  await expect(added).toBeInViewport();
  expect((await rectangleOf(added)).top).toBeCloseTo(top, 0);
  expect((await rectangleOf(first)).top).toBeGreaterThan(top + 10);
  const scroller = listsScroller(page, testInfo.project.name);
  expect((await scrollOf(scroller)).top).toBe(0);
});

/** Opens or folds what `button` folds: the button and what stands above it keep their places. */
async function pressedStays(
  button: Locator,
  above: Locator,
  press = () => button.click(),
) {
  await button.scrollIntoViewIfNeeded();
  const places = async () => [
    (await rectangleOf(above)).top,
    (await rectangleOf(button)).top,
  ];
  const before = await places();
  /* The `<summary>` of a section says so by the `<details>` around it. */
  const expanded = () =>
    button.evaluate(
      (element) =>
        element.ariaExpanded ??
        String((element.parentElement as HTMLDetailsElement).open),
    );
  const open = (await expanded()) === "true";
  await press();
  await expect.poll(expanded).toBe(String(!open));
  (await places()).forEach((top, index) =>
    expect(Math.abs(top - before[index])).toBeLessThanOrEqual(1),
  );
}

test("a section's header keeps its place when the section is opened or closed, also at the end of the page", async ({
  page,
  sessions,
}, { project }) => {
  const { sid } = await sessions.add({
    items: {
      ...Object.fromEntries(
        Array.from({ length: 30 }, (_, index) => [
          `shelf-${index}`,
          { kind: "action", title: `Clear shelf ${index + 1}` },
        ]),
      ),
      ...Object.fromEntries(
        Array.from({ length: 30 }, (_, index) => [
          `fine-${index}`,
          { kind: "action", title: `Fine ${index + 1}`, status: "done" },
        ]),
      ),
      "fines-pr": { kind: "pr", title: "Count the fines", status: "done" },
    },
    initiative: {
      name: "catalogue-migration",
      phases: Array.from({ length: 5 }, (_, index) => ({
        title: `Shelf ${index + 1}`,
        status: "pending",
      })),
    },
  });
  await page.goto(`/#${sid}`);
  const scroller = listsScroller(page, project.name);
  const view = page.locator('[data-view="initiative"] .view-fold');
  const sections = page.locator("details.finished > summary");
  const closed = sections.filter({ hasText: "Closed pull requests" });
  const history = sections.filter({ hasText: "Finished items" });
  await expect(view).toBeVisible();
  for (const header of [view, history]) {
    await scroller.evaluate((lists) => (lists.scrollTop = lists.scrollHeight));
    expect((await scrollOf(scroller)).top).toBeGreaterThan(0);
    await pressedStays(header, view);
    await pressedStays(header, view);
  }
  const byKeyboard = () => history.press("Enter");
  await pressedStays(history, view, byKeyboard);
  await pressedStays(history, view, byKeyboard);

  /* With nothing in sight above the header, and rows in sight below what it opens. */
  await history.click();
  await expect(rowOf(page, "fine-0")).toBeVisible();
  const windowTop =
    project.name === "desk"
      ? (await rectangleOf(scroller)).top
      : (await rectangleOf(page.locator("#phone-bar"))).bottom;
  await scrollRowTo(scroller, closed, windowTop);
  await pressedStays(closed, closed);
  await pressedStays(closed, closed);
});

/** A session whose plan is longer than the window, and a row in the middle of the plan. */
async function readPlan(page: Page, sessions: TestSessions, project: string) {
  const { sid } = await sessions.add({
    items: { "fine-table": { kind: "action", title: "Fines", status: "done" } },
    initiative: {
      name: "catalogue-migration",
      phases: [
        ...Array.from({ length: 40 }, (_, index) => ({
          title: `Shelf ${index + 1}`,
          status: "pending",
          description: "Members find a book by what is written on its shelf.",
        })),
        { title: "Old ledger", status: "completed" },
      ],
    },
  });
  const read = page
    .locator('[data-view="initiative"]')
    .getByRole("listitem")
    .filter({ has: page.locator(".step-number", { hasText: /^Phase 20$/ }) });
  const open = async () => {
    await page.goto(`/#${sid}`);
    await page.locator('[data-view="initiative"] .view-fold').click();
    await scrollRowTo(listsScroller(page, project), read, 300);
    return (await rectangleOf(read)).top;
  };
  return { sid, read, open };
}

for (const anchoring of [true, false])
  test(`the row being read stays in place while the notice of a start and the search field come and go, ${
    anchoring ? "with" : "without"
  } the browser's scroll anchoring`, async ({ page, sessions }, {
    project,
  }) => {
    const { sid, read, open } = await readPlan(page, sessions, project.name);
    await page.clock.install();
    const replies = await BoardReplies.of(page);
    const top = await open();
    if (!anchoring)
      await page.addStyleTag({ content: "* { overflow-anchor: none }" });
    const stays = async (after: string) =>
      expect(
        Math.abs((await rectangleOf(read)).top - top),
        `how far the row is from its place after ${after}`,
      ).toBeLessThanOrEqual(1);
    const notice = page.locator(".window-notice");
    const search = page.locator("#q");
    await expect(search).toBeHidden();

    replies.change((reply) =>
      changeSession(reply, sid, { windowNotice: "Started without monitors." }),
    );
    await replies.read();
    await expect(notice).toBeAttached();
    await stays("the notice came");

    replies.change((reply) =>
      changeSession(reply, sid, {
        needsYou: 1,
        items: [
          {
            id: "new-shelf",
            kind: "action",
            title: "Clear it",
            status: "open",
          },
        ],
      }),
    );
    await replies.read();
    await expect(notice).toHaveCount(0);
    await expect(search).toBeVisible();
    await stays("the notice went and the search field came");

    replies.change(() => {});
    await replies.read();
    await expect(search).toBeHidden();
    await stays("the search field went");
  });

test("the row being read stays in place while a motion runs, and nothing moves where that is not wanted", async ({
  page,
  context,
  board,
  sessions,
}, { project }) => {
  const { sid, read, open } = await readPlan(page, sessions, project.name);
  await page.clock.install();
  const devtools = await context.newCDPSession(page);
  await devtools.send("Animation.enable");
  /* What moves stands still in the middle of it. */
  await devtools.send("Animation.setPlaybackRate", { playbackRate: 0 });
  const moving = () =>
    page.evaluate(
      () =>
        document
          .getAnimations()
          .filter((motion) => motion.playState === "running").length,
    );
  const fold = read.locator("button.fold");

  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.goto(`/#${sid}`);
  const initiative = page.locator('[data-view="initiative"]');
  const header = initiative.locator(".view-fold");
  const group = initiative.locator("button.group-head");
  const firstHeader = page.locator("#main-items .view-head").first();
  const lastPhase = initiative
    .getByRole("listitem")
    .filter({ has: page.locator(".step-number", { hasText: /^Phase 40$/ }) });
  await pressedStays(header, firstHeader);
  await pressedStays(group, lastPhase);
  await pressedStays(group, lastPhase);
  await listsScroller(page, project.name).evaluate(
    (lists) => (lists.scrollTop = 0),
  );
  await pressedStays(header, firstHeader);

  await open();
  await fold.click();
  await expect(read.getByRole("paragraph")).toBeVisible();
  expect(await moving()).toBe(0);
  await fold.click();
  await expect(read.getByRole("paragraph")).toHaveCount(0);
  expect(await moving()).toBe(0);

  await page.emulateMedia({ reducedMotion: "no-preference" });
  const { top } = await rectangleOf(read);
  await fold.click();
  await expect(read.getByRole("paragraph")).toBeVisible();
  expect(await moving()).toBeGreaterThan(0);

  await board.cli(
    "item",
    "--session",
    sid,
    "new-shelf",
    JSON.stringify({ kind: "action", title: "Clear the shelf by the door" }),
  );
  await poll(page);
  await expect(rowOf(page, "new-shelf")).toHaveCount(1);
  expect(await moving()).toBeGreaterThan(0);
  expect(Math.abs((await rectangleOf(read)).top - top)).toBeLessThanOrEqual(1);
});
