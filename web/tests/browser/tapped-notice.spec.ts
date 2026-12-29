import { BoardReplies, changeSession } from "./board-replies";
import {
  closeSheet,
  endOfLists,
  listsScroller,
  openedSheet,
  rowOf,
  shelves,
} from "./overview";
import { rectangleOf, scrollOf } from "./support/geometry";
import { expect, test, type TestSessions } from "./support/test";
import type { BrowserContext, Page } from "@playwright/test";

const ITEM = "shelf-12";

/** The session on screen first, and one with more items than fit in the window. */
async function twoSessions(sessions: TestSessions) {
  const [first, tapped] = await sessions.addAll([
    {
      items: {
        "loan-period": { kind: "decision", title: "How long is a loan?" },
      },
    },
    { items: shelves() },
  ]);
  return { first: first.sid, tapped: tapped.sid };
}

const entries = (page: Page) => page.evaluate(() => history.length);

const addressOf = (sid: string, item: string) =>
  `/#${encodeURIComponent(sid)}/item/${encodeURIComponent(item)}`;

/**
 * The item's sheet is open, and its row under it is wholly in sight, between what stays at the
 * window's top and at its lower edge.
 */
async function expectLanded(page: Page, project: string): Promise<void> {
  await expect(openedSheet(page).locator(".sheet-title")).toHaveText(
    "Label shelf 12",
  );
  const row = rowOf(page, ITEM);
  await expect(async () => {
    const { top, bottom } = await rectangleOf(row);
    const head =
      project === "desk"
        ? (await rectangleOf(page.locator("#main-scroll"))).top
        : (await rectangleOf(page.locator("#phone-bar"))).bottom;
    expect(top).toBeGreaterThanOrEqual(head);
    expect(bottom).toBeLessThanOrEqual(await endOfLists(page, project));
  }).toPass();
  expect((await scrollOf(listsScroller(page, project))).top).toBeGreaterThan(0);
}

/** Sends the board's window what the worker sends it on a tap. */
async function tapInWorker(
  context: BrowserContext,
  page: Page,
  sid: string,
  item: string,
): Promise<void> {
  await page.evaluate(async () => {
    await navigator.serviceWorker.ready;
  });
  const [worker] = context.serviceWorkers();
  await worker.evaluate(
    async (message) => {
      const { clients } = globalThis as unknown as {
        clients: {
          matchAll(
            options: object,
          ): Promise<{ postMessage(data: unknown): void }[]>;
        };
      };
      const windows = await clients.matchAll({
        type: "window",
        includeUncontrolled: true,
      });
      for (const window of windows) window.postMessage(message);
    },
    { type: "agent-board-notification", sid, view: null, item },
  );
}

test("an address with an item opens its session at the item, once", async ({
  page,
  sessions,
}, testInfo) => {
  const { tapped } = await twoSessions(sessions);
  await page.clock.install();
  const replies = await BoardReplies.of(page);
  await page.goto(addressOf(tapped, ITEM));
  await expectLanded(page, testInfo.project.name);
  await expect(rowOf(page, ITEM)).toHaveAttribute("data-landed", "");
  await closeSheet(page);
  await expect(page).toHaveURL(new RegExp(`#${tapped}$`));

  const scroller = listsScroller(page, testInfo.project.name);
  await scroller.evaluate((element) =>
    element.scrollTo({ top: 0, behavior: "instant" }),
  );
  /* The line tells that the page has drawn the new reply. */
  replies.change((reply) =>
    changeSession(reply, tapped, { windowNotice: "Started without monitors." }),
  );
  await replies.read();
  await expect(page.locator(".window-notice")).toBeAttached();
  expect((await scrollOf(scroller)).top).toBe(0);
  await expect(rowOf(page, ITEM)).not.toHaveAttribute("data-landed");
  await expect(openedSheet(page)).toBeHidden();

  await page.reload();
  await expect(rowOf(page, ITEM)).toBeAttached();
  await expect(openedSheet(page)).toBeHidden();
  await expect(rowOf(page, ITEM)).not.toHaveAttribute("data-landed");
});

test("an address with an item, followed in the open page, leads to the item while it waits and else to its session's top", async ({
  page,
  board,
  sessions,
}, testInfo) => {
  const done = "shelf-11";
  const { first, tapped } = await twoSessions(sessions);
  await board.cli(
    "item",
    "--session",
    tapped,
    done,
    JSON.stringify({ status: "done" }),
  );
  const follow = (hash: string) =>
    page.evaluate((address) => {
      location.hash = address;
    }, hash);
  await page.goto(`/#${first}`);
  await expect(rowOf(page, "loan-period")).toBeVisible();

  await follow(addressOf(tapped, done).slice(1));

  await expect(rowOf(page, "shelf-01")).toBeInViewport();
  expect((await scrollOf(listsScroller(page, testInfo.project.name))).top).toBe(
    0,
  );
  await expect(page.locator("[data-landed]")).toHaveCount(0);
  await expect(openedSheet(page)).toBeHidden();

  await follow(`#${first}`);
  await expect(rowOf(page, "loan-period")).toBeVisible();

  await follow(addressOf(tapped, ITEM).slice(1));

  await expectLanded(page, testInfo.project.name);
});

test("a tap the service worker tells of leads to the item", async ({
  page,
  context,
  sessions,
}, testInfo) => {
  const { first, tapped } = await twoSessions(sessions);
  await context.grantPermissions(["notifications"]);
  /* No browser is subscribed, and none asks a push service for anything. */
  await page.addInitScript(() => {
    Object.assign(PushManager.prototype, {
      getSubscription: () => Promise.resolve(null),
      subscribe: () => Promise.reject(new Error("no push service")),
    });
  });
  await page.route("**/api/push", (route) =>
    route.fulfill({ json: { on: true, maySubscribe: true, publicKey: "BA" } }),
  );
  await page.goto(`/#${first}`);
  await expect(rowOf(page, "loan-period")).toBeVisible();

  const before = await entries(page);
  await tapInWorker(context, page, tapped, ITEM);

  await expectLanded(page, testInfo.project.name);
  expect(await entries(page), "a sheet that no press opened has no entry").toBe(
    before,
  );
});
