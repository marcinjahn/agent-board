import type { Locator, Page } from "@playwright/test";

import { BoardReplies, changeSession } from "./board-replies";
import { openPlace } from "./navigation";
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
      const { sid } = await sessions.add({ items: shelves(40) });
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
        order: 1,
      });
      await poll(page);
      await expect(rowOf(page, "new-shelf")).toHaveCount(1);
      await stays("a row was added above");

      const shorter = (await rectangleOf(rowOf(page, "shelf-02"))).height;
      const longer = "Two of the labels have the wrong colour. ".repeat(6);
      await change("shelf-02", { title: longer.trim() });
      await poll(page);
      await expect(rowOf(page, "shelf-02")).toContainText("the wrong colour");
      expect(
        (await rectangleOf(rowOf(page, "shelf-02"))).height,
      ).toBeGreaterThan(shorter);
      await stays("a row above became higher");

      await change("shelf-03", { status: "dropped" });
      await poll(page);
      await expect(rowOf(page, "shelf-03")).toHaveCount(0);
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
  const open = (await button.getAttribute("aria-expanded")) === "true";
  await press();
  await expect(button).toHaveAttribute("aria-expanded", String(!open));
  (await places()).forEach((top, index) =>
    expect(Math.abs(top - before[index])).toBeLessThanOrEqual(1),
  );
}

test("a fold's header keeps its place when the fold is opened or closed, also at the end of the page", async ({
  page,
  sessions,
}, { project }) => {
  const actions = (name: string, more: object = {}) =>
    Object.fromEntries(
      Array.from({ length: 30 }, (_, index) => [
        `${name}-${index}`,
        { kind: "action", title: `Clear ${name} ${index + 1}`, ...more },
      ]),
    );
  const { sid } = await sessions.add({
    items: {
      ...actions("shelf"),
      ...actions("fine", { status: "done" }),
      ...actions("label", { kind: "waiting" }),
      ...actions("note", {
        kind: "report",
        body: "Nothing to add.",
        status: "done",
      }),
      ...actions("pull", { kind: "pr", status: "done" }),
    },
    deployments: Array.from({ length: 5 }, (_, index) => ({
      number: index + 1,
      title: `Print shelf labels ${index + 1}`,
      state: "succeeded",
    })),
    initiative: {
      name: "catalogue-migration",
      phases: [
        ...Array.from({ length: 30 }, (_, index) => ({
          title: `Shelf ${index + 1}`,
          status: "pending",
        })),
        { title: "Old ledger", status: "completed" },
      ],
    },
  });
  await page.goto(`/#${sid}`);
  const scroller = listsScroller(page, project.name);
  const first = page.locator("#main-items [data-item]").first();
  await expect(first).toBeVisible();
  for (const fold of ["read-reports", "finished-items", "finished-prs"]) {
    const header = page.locator(`#${fold}-toggle`);
    await scroller.evaluate((lists) => (lists.scrollTop = lists.scrollHeight));
    expect((await scrollOf(scroller)).top).toBeGreaterThan(0);
    await pressedStays(header, first);
    await pressedStays(header, first);
    const byKeyboard = () => header.press("Enter");
    await pressedStays(header, first, byKeyboard);
    await pressedStays(header, first, byKeyboard);
  }

  /* A view's fold, with nothing in sight above its header and rows below what it folds. */
  const deployed = page.locator(
    '[data-view="deployments"] button[aria-expanded]',
  );
  const windowTop =
    project.name === "desk"
      ? (await rectangleOf(scroller)).top
      : (await rectangleOf(page.locator("#phone-bar"))).bottom;
  await scrollRowTo(scroller, deployed, windowTop);
  await pressedStays(deployed, deployed);
  await pressedStays(deployed, deployed);

  await openPlace(page, "initiative");
  const completed = page.locator("#initiative-completed-toggle");
  await pressedStays(completed, completed);
  await pressedStays(completed, completed);
});

for (const anchoring of [true, false])
  test(`the row being read stays in place while the notice of a start comes and goes above it, ${
    anchoring ? "with" : "without"
  } the browser's scroll anchoring`, async ({ page, sessions }, {
    project,
  }) => {
    const { sid } = await sessions.add({
      deployments: Array.from({ length: 30 }, (_, index) => ({
        number: index + 1,
        title: `Print shelf labels ${index + 1}`,
        state: "succeeded",
      })),
    });
    await page.clock.install();
    const replies = await BoardReplies.of(page);
    await page.goto(`/#${sid}`);
    /* The latest finished stands first, so which one is in the middle depends on the clock. */
    const read = page.locator('#main-items [data-item^="deploy-"]').nth(14);
    await scrollRowTo(listsScroller(page, project.name), read, 300);
    const { top } = await rectangleOf(read);
    if (!anchoring)
      await page.addStyleTag({ content: "* { overflow-anchor: none }" });
    const stays = async (after: string) =>
      expect(
        Math.abs((await rectangleOf(read)).top - top),
        `how far the row is from its place after ${after}`,
      ).toBeLessThanOrEqual(1);
    const notice = page.locator(".window-notice");

    replies.change((reply) =>
      changeSession(reply, sid, { windowNotice: "Started without monitors." }),
    );
    await replies.read();
    await expect(notice).toBeAttached();
    await stays("the notice came");

    replies.change((reply) => {
      changeSession(reply, sid, { needsYou: 1 });
      const session = reply.sessions.find(({ id }) => id === sid)!;
      (session.items as object[]).push({
        id: "new-shelf",
        kind: "action",
        title: "Clear it",
        status: "open",
      });
    });
    await replies.read();
    await expect(notice).toHaveCount(0);
    await expect(rowOf(page, "new-shelf")).toBeAttached();
    await stays("the notice went and a row came");

    replies.change(() => {});
    await replies.read();
    await expect(rowOf(page, "new-shelf")).toHaveCount(0);
    await stays("the row went");
  });

/** A session whose plan is longer than the window, and a row in the middle of the plan. */
async function readPlan(page: Page, sessions: TestSessions, project: string) {
  const phases = [
    ...Array.from({ length: 40 }, (_, index) => ({
      title: `Shelf ${index + 1}`,
      status: "pending",
      ...(index === 19
        ? { tasks: [{ id: 1, title: "Sort", status: "pending" }] }
        : {}),
    })),
    { title: "Old ledger", status: "completed" },
  ];
  const plan = { name: "catalogue-migration", phases };
  const { sid } = await sessions.add({ initiative: plan });
  const read = page.locator(
    '[data-view="initiative"] [data-step$="/phase/20"]',
  );
  const open = async () => {
    await page.goto(`/#${sid}/initiative`);
    await scrollRowTo(listsScroller(page, project), read, 300);
    return (await rectangleOf(read)).top;
  };
  return { sid, plan, read, open };
}

test("the row being read stays in place while a motion runs, and nothing moves where that is not wanted", async ({
  page,
  context,
  board,
  sessions,
}, { project }) => {
  const { sid, plan, read, open } = await readPlan(
    page,
    sessions,
    project.name,
  );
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
  const initiative = page.locator('[data-view="initiative"]');
  const fold = initiative.getByRole("button", { name: "Tasks of phase 20" });
  const task = initiative.locator('[data-step$="/phase/20/task/1"]');

  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.goto(`/#${sid}/initiative`);
  const completed = page.locator("#initiative-completed-toggle");
  const lastPhase = initiative.locator('[data-step$="/phase/40"]');
  await pressedStays(completed, lastPhase);
  await pressedStays(completed, lastPhase);

  await open();
  await fold.click();
  await expect(task).toBeVisible();
  expect(await moving()).toBe(0);
  await fold.click();
  await expect(task).toHaveCount(0);
  expect(await moving()).toBe(0);

  await page.emulateMedia({ reducedMotion: "no-preference" });
  const { top } = await rectangleOf(read);
  await fold.click();
  await expect(task).toBeVisible();
  expect(await moving()).toBeGreaterThan(0);

  /* A phase above the row being read becomes higher. */
  const longer = "Shelf 2, the one by the window of the reading room ".repeat(
    5,
  );
  const withLonger = { ...plan.phases[1], title: longer.trim() };
  board.changeInitiative(sid, {
    ...plan,
    phases: plan.phases.with(1, withLonger),
  });
  await expect(async () => {
    await poll(page);
    await expect(initiative).toContainText(longer.trim(), { timeout: 1000 });
  }).toPass({ timeout: 15000 });
  expect(await moving()).toBeGreaterThan(0);
  expect(Math.abs((await rectangleOf(read)).top - top)).toBeLessThanOrEqual(1);

  /* So does one whose sentence grows. What makes a sentence this long moves the phase too, so the
     words are put into the reply. */
  const above = initiative.locator('[data-step$="/phase/2"]');
  const { height } = await rectangleOf(above);
  const sentence =
    "after the shelf by the door, the shelf by the stairs and the shelf in the cellar, ".repeat(
      5,
    ) + "all of them empty";
  await page.route(/\/api\/sessions\/[^/]+\/initiative$/, async (route) => {
    const response = await route.fetch();
    const sent = await response.json();
    sent.phases[1].says = { text: sentence, mark: "open", short: sentence };
    await route.fulfill({ response, json: sent });
  });
  /* The page asks for the plan again when it has changed. */
  board.changeInitiative(sid, {
    ...plan,
    phases: plan.phases
      .with(1, withLonger)
      .with(2, { ...plan.phases[2], title: "Shelf C" }),
  });
  await expect(async () => {
    await poll(page);
    await expect(above).toContainText(sentence, { timeout: 1000 });
  }).toPass({ timeout: 15000 });
  expect((await rectangleOf(above)).height).toBeGreaterThan(height);
  expect(Math.abs((await rectangleOf(read)).top - top)).toBeLessThanOrEqual(1);
});
