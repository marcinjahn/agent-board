import type { BrowserContext, Page } from "@playwright/test";

import { expectBuild } from "./support/stand-in-host";

/** Waits until the kept page of this device is that page build and no other. */
export async function expectKept(page: Page, build: string): Promise<void> {
  await page.waitForFunction(async (build) => {
    const names = (await caches.keys()).filter((name) =>
      name.includes(":build:"),
    );
    const documents = await Promise.all(
      names.map(async (cacheName) =>
        (await caches.match("./", { cacheName }))?.text(),
      ),
    );
    return (
      documents.length === 1 && !!documents[0]?.includes(`-build-${build}.js`)
    );
  }, build);
}

/** Counts how often the page has been loaded. */
function countLoads(page: Page): () => number {
  let loads = 0;
  page.on("domcontentloaded", () => loads++);
  return () => loads;
}

/** A page on the host's first page build, which the device then keeps and a worker answers for. */
export async function openFirst(context: BrowserContext, address = "/") {
  await context.clock.install();
  const opened = await openAgain(context, address);
  const { page } = opened;
  await expectBuild(page, "first");
  await expectKept(page, "first");
  await page.waitForFunction(() => navigator.serviceWorker.controller !== null);
  return opened;
}

export async function openAgain(context: BrowserContext, address = "/") {
  const page = await context.newPage();
  const loads = countLoads(page);
  await page.goto(address);
  return { page, loads };
}
