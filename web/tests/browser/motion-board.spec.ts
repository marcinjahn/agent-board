import type { BrowserContext, Locator, Page } from "@playwright/test";

import { backToList, openPlace } from "./navigation";
import {
  listsScroller,
  openedSheet,
  poll,
  rowOf,
  scrollRowTo,
  shelves,
} from "./overview";
import { rectangleOf } from "./support/geometry";
import { expect, test, type TestSessions } from "./support/test";

/** What moves stands at its start until a test sets its clock. */
async function freezeMotions(page: Page, context: BrowserContext) {
  await page.emulateMedia({ reducedMotion: "no-preference" });
  const devtools = await context.newCDPSession(page);
  await devtools.send("Animation.enable");
  await devtools.send("Animation.setPlaybackRate", { playbackRate: 0 });
}

/** The motions of what is inside `within` that come to an end, each with what it animates. */
function motions(page: Page, within = "#app") {
  return page.evaluate(
    (selector) =>
      document.getAnimations().flatMap((motion) => {
        const effect = motion.effect as KeyframeEffect;
        const target = effect.target;
        if (
          effect.getComputedTiming().endTime === Infinity ||
          !target?.closest(selector)
        )
          return [];
        const properties = effect
          .getKeyframes()
          .flatMap((frame) => Object.keys(frame))
          .filter(
            (name) =>
              !["offset", "computedOffset", "easing", "composite"].includes(
                name,
              ),
          );
        return [{ properties }];
      }),
    within,
  );
}

function finishMotions(page: Page) {
  return page.evaluate(() => {
    for (const motion of document.getAnimations())
      if (motion.effect?.getComputedTiming().endTime !== Infinity)
        motion.finish();
  });
}

/** Holds every motion that comes to an end at `time` ms. */
function holdMotionsAt(page: Page, time: number) {
  return page.evaluate((at) => {
    for (const motion of document.getAnimations()) {
      if (motion.effect?.getComputedTiming().endTime === Infinity) continue;
      motion.pause();
      motion.currentTime = at;
    }
  }, time);
}

/** The top of `row` in every frame of the motions now on the page. */
async function topsThroughMotion(page: Page, row: Locator) {
  const tops: number[] = [];
  for (let time = 0; time <= 1600; time += 32) {
    await holdMotionsAt(page, time);
    tops.push((await rectangleOf(row)).top);
  }
  return tops;
}

async function addShelves(sessions: TestSessions) {
  return sessions.add({
    items: shelves(40),
    initiative: {
      name: "catalogue-migration",
      phases: [{ title: "Old ledger", status: "pending" }],
    },
  });
}

const newShelf = (order: number) =>
  JSON.stringify({ kind: "action", title: "Clear the door", order });

test("a new row comes once, and the row it pushes can be pressed on its way", async ({
  page,
  context,
  board,
  sessions,
}) => {
  const { sid } = await addShelves(sessions);
  await page.clock.install();
  await freezeMotions(page, context);
  await page.goto(`/#${sid}`);
  const pushed = rowOf(page, "shelf-02");
  await expect(pushed).toBeVisible();
  expect(await motions(page, "#main-items")).toEqual([]);
  const before = (await rectangleOf(pushed)).top;

  await board.cli("item", "--session", sid, "new-shelf", newShelf(15));
  await poll(page);
  const added = page.locator('#main-items li:has([data-item="new-shelf"])');
  await expect(added).toHaveAttribute("data-arrived", "");
  await expect(page.locator("#main-items [data-grew]").first()).toBeAttached();
  const running = await motions(page);
  expect(running.length).toBeGreaterThan(0);
  for (const { properties } of running)
    for (const property of properties)
      expect(["transform", "opacity", "color"]).toContain(property);

  await holdMotionsAt(page, 210);
  const between = (await rectangleOf(pushed)).top;
  await finishMotions(page);
  const after = (await rectangleOf(pushed)).top;
  expect(after).toBeGreaterThan(before);
  expect(between).toBeGreaterThan(before);
  expect(between).toBeLessThan(after);
  await expect(added).not.toHaveAttribute("data-arrived");
  await expect(page.locator("[data-gliding], [data-grew]")).toHaveCount(0);

  await poll(page);
  expect(await motions(page, "#main-items")).toEqual([]);

  await board.cli("item", "--session", sid, "other-shelf", newShelf(16));
  await poll(page);
  await expect(rowOf(page, "other-shelf")).toBeAttached();
  await holdMotionsAt(page, 210);
  await pushed.click();
  await expect(openedSheet(page)).toContainText("Label shelf 02");
});

test("nothing comes in after a switch of place or a search", async ({
  page,
  context,
  board,
  sessions,
}) => {
  const { sid } = await addShelves(sessions);
  await page.clock.install();
  await freezeMotions(page, context);
  await page.goto(`/#${sid}`);
  await expect(rowOf(page, "shelf-01")).toBeVisible();

  await openPlace(page, "initiative");
  await board.cli("item", "--session", sid, "new-shelf", newShelf(1));
  await poll(page);
  await openPlace(page, "items");
  await expect(rowOf(page, "new-shelf")).toBeVisible();
  await expect(page.locator("#main-items [data-arrived]")).toHaveCount(0);
  /* The place itself fades in; nothing within it moves. */
  expect(await motions(page, "#main-items > *")).toEqual([]);

  const search = page.getByRole("searchbox", { name: "Search items" });
  for (const query of ["shelf 1", ""]) {
    await search.fill(query);
    await expect(rowOf(page, "shelf-02")).toHaveCount(query ? 0 : 1);
    await expect(page.locator("#main-items [data-arrived]")).toHaveCount(0);
    expect(await motions(page, "#main-items > *")).toEqual([]);
  }
});

test("the row the place is kept on stays in every frame", async ({
  page,
  context,
  board,
  sessions,
}, { project }) => {
  const { sid } = await addShelves(sessions);
  await page.clock.install();
  await freezeMotions(page, context);
  await page.goto(`/#${sid}`);
  const read = rowOf(page, "shelf-10");
  await scrollRowTo(listsScroller(page, project.name), read, 250);
  const { top } = await rectangleOf(read);
  const stays = async () => {
    for (const at of await topsThroughMotion(page, read))
      expect(Math.abs(at - top)).toBeLessThanOrEqual(1);
  };

  await board.cli("item", "--session", sid, "below", newShelf(105));
  await poll(page);
  await expect(rowOf(page, "below")).toBeAttached();
  await stays();

  /* The next update finds the last one on its way. */
  await holdMotionsAt(page, 200);
  await board.cli("item", "--session", sid, "above", newShelf(1));
  await poll(page);
  await expect(rowOf(page, "above")).toBeAttached();
  await stays();
});

test("a tick while rows are on their way leaves none of them standing", async ({
  page,
  context,
  sessions,
}) => {
  const { sid } = await addShelves(sessions);
  await page.clock.install();
  await freezeMotions(page, context);
  await page.goto(`/#${sid}`);

  /* Only the sheet's own, so that the rows are still on their way at the next tick. */
  const finishSheetMotions = () =>
    page.evaluate(() => {
      for (const motion of document.getAnimations())
        if ((motion.effect as KeyframeEffect).target?.closest("dialog"))
          motion.finish();
    });
  for (const item of ["shelf-01", "shelf-02"]) {
    await rowOf(page, item).click();
    await finishSheetMotions();
    await openedSheet(page).locator(`#chk-${item}`).click();
    await finishSheetMotions();
    await expect(openedSheet(page)).toBeHidden();
  }

  expect(
    await page.evaluate(
      () =>
        document
          .getAnimations()
          .filter((motion) => motion.playState === "paused").length,
    ),
  ).toBe(0);
});

test("a row that leaves fades while the rows below close up", async ({
  page,
  context,
  board,
  sessions,
}) => {
  const { sid } = await addShelves(sessions);
  await page.clock.install();
  await freezeMotions(page, context);
  await page.goto(`/#${sid}`);
  const next = rowOf(page, "shelf-02");
  await expect(next).toBeVisible();
  const before = (await rectangleOf(next)).top;

  await board.cli("done", "--session", sid, "shelf-01");
  await poll(page);
  const copy = page.locator("#main-items .leaving");
  await expect(copy).toHaveAttribute("aria-hidden", "true");
  await expect(copy).toHaveAttribute("inert", "");
  await expect(copy).toHaveCSS("pointer-events", "none");
  await expect(copy.locator("xpath=..")).toHaveCSS("position", "relative");
  await expect(copy).toContainText("Label shelf 01");
  await expect(copy.locator("[id], [data-item]")).toHaveCount(0);
  await expect(rowOf(page, "shelf-01")).toHaveCount(0);
  expect(
    await copy
      .locator("button")
      .first()
      .evaluate((button: HTMLElement) => {
        button.focus();
        return document.activeElement === button;
      }),
  ).toBe(false);

  /* Within the glide, which the wait for what goes puts off. A motion held past its end is not
     listed any more, so the clock only goes forward. */
  await holdMotionsAt(page, 300);
  const between = (await rectangleOf(next)).top;
  await next.click();
  await expect(openedSheet(page)).toContainText("Label shelf 02");
  await finishMotions(page);
  await expect(copy).toHaveCount(0);
  await expect(page.locator("[data-holds-leaving]")).toHaveCount(0);
  const after = (await rectangleOf(next)).top;
  expect(after).toBeLessThan(before);
  expect(between).toBeGreaterThan(after);
  expect(between).toBeLessThan(before);
});

test("the row the place is kept on stays while a row above it leaves", async ({
  page,
  context,
  board,
  sessions,
}, { project }) => {
  const { sid } = await addShelves(sessions);
  await page.clock.install();
  await freezeMotions(page, context);
  await page.goto(`/#${sid}`);
  const read = rowOf(page, "shelf-10");
  await scrollRowTo(listsScroller(page, project.name), read, 250);
  const { top } = await rectangleOf(read);

  /* The topmost row in sight: it is seen to leave, and nothing kept stands above it. */
  const leaving = await listsScroller(page, project.name).evaluate(
    (scroller) => {
      const from = scroller.getBoundingClientRect().top;
      const first = [
        ...scroller.querySelectorAll('#main-items li [id^="it-"]'),
      ].find((row) => row.closest("li")!.getBoundingClientRect().bottom > from);
      return first!.id.slice("it-".length);
    },
  );
  expect(leaving < "shelf-10", "a row above the one read").toBe(true);

  await board.cli("done", "--session", sid, leaving);
  await poll(page);
  await expect(page.locator("#main-items .leaving")).toBeAttached();
  for (const at of await topsThroughMotion(page, read))
    expect(Math.abs(at - top)).toBeLessThanOrEqual(1);
});

test("the report of a pause all comes in at the foot of the list", async ({
  page,
  context,
  sessions,
  isMobile,
}) => {
  const { sid } = await sessions.add({
    turn: { state: "working", minutes: 1 },
  });
  await page.route("**/api/session-controls", (route) =>
    route.fulfill({ json: { sessions: { [sid]: { pausable: true } } } }),
  );
  await page.route("**/api/pauses", (route) =>
    route.fulfill({
      json: {
        asked: [{ sid, title: "Shop" }],
        held: [],
        notReached: [],
        leftAlone: {
          idle: 0,
          alreadyPaused: 0,
          cannotBePaused: 0,
          starting: 0,
        },
      },
    }),
  );
  await freezeMotions(page, context);
  await page.goto(`/#${sid}`);
  if (isMobile) await backToList(page);
  await page.locator("#pause-all-open").click();
  await finishMotions(page);

  await page.getByRole("button", { name: "Pause", exact: true }).click();
  const report = page.locator("#pause-all-report");
  await expect(report).toHaveAttribute("data-arrived", "");
  await finishMotions(page);
  await expect(report).not.toHaveAttribute("data-arrived");
});

test("the mark of a session at work breathes, and no other", async ({
  page,
  sessions,
}) => {
  const working = await sessions.add({
    turn: { state: "working", minutes: 1 },
  });
  await sessions.add();
  await page.emulateMedia({ reducedMotion: "no-preference" });
  await page.goto(`/#${working.sid}`);
  await expect(page.locator("#tabs .grouped-mark[data-working]")).toHaveCount(
    1,
  );

  const breathing = () =>
    page.evaluate(() =>
      document.getAnimations().flatMap((motion) => {
        const { target } = motion.effect as KeyframeEffect;
        return (motion as CSSAnimation).animationName === "working-pulse"
          ? [target!.matches("[data-working]")]
          : [];
      }),
    );
  await expect.poll(breathing).not.toEqual([]);
  expect(await breathing()).not.toContain(false);

  await page.emulateMedia({ reducedMotion: "reduce" });
  await expect.poll(breathing).toEqual([]);
});

test("nothing moves where motion is not wanted", async ({
  page,
  board,
  sessions,
}) => {
  const { sid } = await addShelves(sessions);
  await page.clock.install();
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.goto(`/#${sid}`);
  await expect(rowOf(page, "shelf-01")).toBeVisible();

  await board.cli("item", "--session", sid, "new-shelf", newShelf(1));
  await poll(page);
  await expect(rowOf(page, "new-shelf")).toBeVisible();
  expect(await motions(page)).toEqual([]);
  await expect(page.locator("[data-arrived], [data-grew]")).toHaveCount(0);

  await board.cli("done", "--session", sid, "shelf-01");
  await poll(page);
  await expect(rowOf(page, "shelf-01")).toHaveCount(0);
  await expect(page.locator(".leaving")).toHaveCount(0);
});
