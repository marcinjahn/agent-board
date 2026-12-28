import { BoardReplies, changeSession } from "./board-replies";
import { listsScroller, rowOf, shelves } from "./overview";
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

const addressOf = (sid: string, item: string) =>
  `/#${encodeURIComponent(sid)}/item/${encodeURIComponent(item)}`;

/** The item is marked and wholly in the window, below what stays at its top. */
async function expectLanded(page: Page, project: string): Promise<void> {
  const row = rowOf(page, ITEM);
  await expect(row).toBeVisible();
  await expect(async () => {
    const { top, bottom } = await rectangleOf(row);
    const head =
      project === "desk"
        ? (await rectangleOf(page.locator("#main-scroll"))).top
        : (await rectangleOf(page.locator("#phone-bar"))).bottom;
    expect(top).toBeGreaterThanOrEqual(head);
    expect(bottom).toBeLessThanOrEqual(page.viewportSize()!.height);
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

  await page.reload();
  await expect(rowOf(page, ITEM)).toBeAttached();
  await expect(rowOf(page, ITEM)).not.toHaveAttribute("data-landed");
});

test("an address with an item, followed in the open page, leads to the item", async ({
  page,
  sessions,
}, testInfo) => {
  const { first, tapped } = await twoSessions(sessions);
  await page.goto(`/#${first}`);
  await expect(rowOf(page, "loan-period")).toBeVisible();

  await page.evaluate((address) => {
    location.hash = address;
  }, addressOf(tapped, ITEM).slice(1));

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

  await tapInWorker(context, page, tapped, ITEM);

  await expectLanded(page, testInfo.project.name);
});

test("an item that no longer waits opens its session at the top", async ({
  page,
  board,
  sessions,
}, testInfo) => {
  const { first, tapped } = await twoSessions(sessions);
  await board.cli(
    "item",
    "--session",
    tapped,
    ITEM,
    JSON.stringify({ status: "done" }),
  );
  await page.goto(`/#${first}`);
  await expect(rowOf(page, "loan-period")).toBeVisible();

  await page.evaluate((address) => {
    location.hash = address;
  }, addressOf(tapped, ITEM).slice(1));

  await expect(rowOf(page, "shelf-01")).toBeInViewport();
  expect((await scrollOf(listsScroller(page, testInfo.project.name))).top).toBe(
    0,
  );
  await expect(page.locator("[data-landed]")).toHaveCount(0);
});
