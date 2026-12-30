import type { Page } from "@playwright/test";

import { BoardReplies, changeSession } from "./board-replies";
import { expect, test } from "./support/test";

/** Stands in for the system, whose icon no test can see, and says what it was last told. */
async function standInIcon(page: Page) {
  await page.addInitScript(() => {
    const told = (count: string) => {
      document.documentElement.dataset.iconCount = count;
      return Promise.resolve();
    };
    Object.assign(Navigator.prototype, {
      setAppBadge: (count: number) => told(String(count)),
      clearAppBadge: () => told("none"),
    });
    /* A headless browser denies notifications also where they were granted. */
    Object.defineProperty(Notification, "permission", { value: "granted" });
    /* No browser is subscribed, and none asks a push service for anything. */
    Object.assign(PushManager.prototype, {
      getSubscription: () => Promise.resolve(null),
      subscribe: () => Promise.reject(new Error("no push service")),
    });
  });
  return page.locator("html");
}

test("the app's icon says the same count as the tab, and none once nothing waits", async ({
  page,
  sessions,
}) => {
  const items = {
    "loan-period": { kind: "decision", title: "How long is a loan?" },
    "opening-hours": { kind: "decision", title: "Open on Sundays?" },
  };
  const added = await sessions.addAll([{ items }, { items }]);
  const icon = await standInIcon(page);
  await page.clock.install();
  const replies = await BoardReplies.of(page);
  await page.goto("/");

  await expect(page).toHaveTitle(/^\(\d+\) /);
  const [, count] = /^\((\d+)\)/.exec(await page.title())!;
  expect(Number(count)).toBeGreaterThan(1);
  await expect(icon).toHaveAttribute("data-icon-count", count!);

  replies.change((reply) => {
    for (const { sid } of added) changeSession(reply, sid, { items: [] });
  });
  await replies.read();

  await expect(page).not.toHaveTitle(/^\(/);
  await expect(icon).toHaveAttribute("data-icon-count", "none");
});
