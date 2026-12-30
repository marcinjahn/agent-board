import type { Page } from "@playwright/test";

import { changeSession } from "./board-replies";
import { deployEntry, deployOffer, DeployQueue, pullUrl } from "./deploy-queue";
import { openedSheet, openItem } from "./overview";
import { PhoneKeyboard } from "./phone-keyboard";
import { expect, test as base, testOnKeptSession } from "./support/test";
import type { TestSessions } from "./support/test";

/* The clock is installed for `queue.read()`. */
const test = testOnKeptSession.extend<{ queue: DeployQueue }>({
  queue: async ({ page, keptSession: _onTheBoard }, use) => {
    await page.clock.install();
    await use(await DeployQueue.of(page));
  },
});

const PATH = "/api/deploy-requests";
const NOTE = "stop before the production deploy and wait for my signal";
const FRAME_MS = 17;

const place = (page: Page) => page.locator("#deploys-place");
const underWay = (page: Page) => page.locator("#deploys-under-way");
const formSheet = (page: Page) => page.locator("#deploy-form");
const field = (page: Page) =>
  formSheet(page).getByLabel("Note for the hub (optional)");
const button = (page: Page, name: string) =>
  formSheet(page).getByRole("button", { name, exact: true });
const offerButton = (page: Page, number: number) =>
  place(page).getByRole("button", {
    name: `Deploy ferry-times#${number}`,
    exact: true,
  });

/** Keeps the requests for a deploy from their answer until the returned function is called. */
async function holdRequests(page: Page): Promise<() => void> {
  let release!: () => void;
  const released = new Promise<void>((resolve) => (release = resolve));
  await page.route(/\/api\/deploy-requests$/, async (route) => {
    await released;
    await route.fallback();
  });
  return release;
}

/** A session on screen whose one item is a pull request, of which the server says `fields`. */
async function openPullRequest(
  page: Page,
  sessions: TestSessions,
  fields: Record<string, unknown>,
) {
  const { sid } = await sessions.add({
    items: { "pr-41": { kind: "action", title: "Timetable 41" } },
  });
  await page.clock.install();
  const queue = await DeployQueue.of(page, (reply) => {
    const session = reply.sessions.find(({ id }) => id === sid);
    const [item] = (session?.items ?? []) as Record<string, unknown>[];
    changeSession(reply, sid, {
      items: [{ ...item, kind: "pr", url: pullUrl(41), ...fields }],
    });
  });
  await page.goto(`/#${sid}`);
  return { queue, sheet: await openItem(page, "pr-41") };
}

test("an offer is deployed with a note, and its entry is there before the server answers", async ({
  page,
  queue,
  keptSession: { sid },
}) => {
  queue.offers = [deployOffer(sid, 41), deployOffer(sid, 42)];
  await page.goto("/#deploys");
  const release = await holdRequests(page);
  await offerButton(page, 41).click();
  await expect(field(page)).toBeFocused();
  await expect(field(page)).toHaveValue("");
  await expect(field(page)).toHaveAttribute("placeholder", NOTE);
  expect(queue.sent, "opening the form sends nothing").toEqual([]);

  await field(page).fill(NOTE);
  await button(page, "Deploy").click();
  await expect(button(page, "Deploy")).toBeDisabled();
  await expect(underWay(page)).toContainText("Timetable 41");
  await expect(underWay(page)).toContainText(NOTE);
  await expect(offerButton(page, 41)).toHaveCount(0);
  await expect(offerButton(page, 42)).toBeAttached();

  queue.offers = [deployOffer(sid, 42)];
  queue.entries = [deployEntry(41, { state: "requested" })];
  release();
  await expect(formSheet(page)).toBeHidden();
  await expect(underWay(page).locator("li")).toHaveCount(1);
  expect(queue.sent).toEqual([
    { path: PATH, body: { url: pullUrl(41), note: NOTE } },
  ]);
});

test("no note is sent where none is written, and Cancel sends nothing at all", async ({
  page,
  queue,
  keptSession: { sid },
}) => {
  queue.offers = [deployOffer(sid, 41)];
  await page.goto("/#deploys");
  await offerButton(page, 41).click();
  await field(page).fill("after noon");
  await button(page, "Cancel").click();
  await expect(formSheet(page)).toBeHidden();
  await expect(offerButton(page, 41)).toBeFocused();
  expect(queue.sent).toEqual([]);

  await offerButton(page, 41).click();
  await expect(field(page)).toHaveValue("");
  await button(page, "Deploy").click();
  await expect(formSheet(page)).toBeHidden();
  expect(queue.sent).toEqual([{ path: PATH, body: { url: pullUrl(41) } }]);
});

test("a refusal takes the entry back and leaves the form with its text", async ({
  page,
  queue,
  keptSession: { sid },
}) => {
  queue.offers = [deployOffer(sid, 41)];
  queue.refusal = "The pull request is closed.";
  await page.goto("/#deploys");
  const release = await holdRequests(page);
  await offerButton(page, 41).click();
  await field(page).fill(NOTE);
  await button(page, "Deploy").click();
  await expect(underWay(page)).toContainText("Timetable 41");

  release();
  await expect(formSheet(page)).toContainText(queue.refusal);
  await expect(underWay(page)).toHaveCount(0);
  await expect(field(page)).toHaveValue(NOTE);

  queue.refusal = "";
  await expect(button(page, "Deploy")).toBeEnabled();
  await button(page, "Deploy").click();
  await expect(formSheet(page)).toBeHidden();
  expect(queue.sent).toHaveLength(2);
  expect(queue.sent[1]).toEqual(queue.sent[0]);
});

test("a request is queued also where no hub can be started, and the line of the hub says why", async ({
  page,
  queue,
  keptSession: { sid },
}) => {
  queue.missing = "no deploy hub runs and the board cannot start one";
  queue.offers = [deployOffer(sid, 41)];
  await page.goto("/#deploys");
  const release = await holdRequests(page);
  await offerButton(page, 41).click();
  await field(page).fill(NOTE);
  await button(page, "Deploy").click();
  await expect(underWay(page)).toContainText("Timetable 41");

  queue.offers = [];
  queue.entries = [
    deployEntry(41, {
      state: "requested",
      section: "waiting",
      waits: "needs_hub",
    }),
  ];
  queue.hub = {
    state: "none",
    needing: 1,
    canStart: false,
    problem: "no directory is set",
  };
  release();
  await expect(formSheet(page)).toBeHidden();
  await expect(page.locator("#deploys-waiting")).toContainText("Timetable 41");
  await expect(page.locator("#deploys-hub")).toContainText(
    "No hub can be started: no directory is set",
  );
  await expect(place(page)).not.toContainText(queue.missing);
});

test("a note that is too long cannot be sent", async ({
  page,
  queue,
  keptSession: { sid },
}) => {
  queue.offers = [deployOffer(sid, 41)];
  await page.goto("/#deploys");
  await offerButton(page, 41).click();
  await field(page).fill("a".repeat(501));
  await expect(button(page, "Deploy")).toBeDisabled();
  await field(page).fill("a".repeat(500));
  await expect(button(page, "Deploy")).toBeEnabled();
});

test("deploying again starts with the note of the entry", async ({
  page,
  queue,
}) => {
  queue.entries = [
    deployEntry(41, {
      section: "waiting",
      waits: "failed",
      state: "failed",
      note: { text: "after noon", at: "2026-03-02T09:00:00Z" },
      can: ["deploy_again"],
    }),
  ];
  await page.goto("/#deploys/ferry-41");
  await page
    .locator("#deploy-entry")
    .getByRole("button", { name: "Deploy again", exact: true })
    .click();
  await expect(page.locator("#deploy-entry")).toBeHidden();
  await expect(field(page)).toHaveValue("after noon");
  const release = await holdRequests(page);
  await field(page).fill("before noon");
  await button(page, "Deploy").click();
  await expect(underWay(page)).toContainText("before noon");
  await expect(page.locator("#deploys-waiting")).toHaveCount(0);
  release();
  await expect(formSheet(page)).toBeHidden();
  expect(queue.sent).toEqual([
    { path: PATH, body: { url: pullUrl(41), note: "before noon" } },
  ]);
});

base(
  "an offered pull request is deployed from its own sheet",
  async ({ page, sessions }) => {
    const { queue, sheet } = await openPullRequest(page, sessions, {
      deploy: { can: true },
      deployReady: true,
    });
    await expect(sheet).toContainText("offered for deploy");
    await sheet.getByRole("button", { name: "Deploy", exact: true }).click();
    await expect(field(page)).toBeFocused();
    await expect(openedSheet(page)).toBeHidden();
    await button(page, "Deploy").click();
    await expect(formSheet(page)).toBeHidden();
    expect(queue.sent).toEqual([{ path: PATH, body: { url: pullUrl(41) } }]);
  },
);

base(
  "a pull request in the queue says its state and leads to its entry",
  async ({ page, sessions }) => {
    const { queue, sheet } = await openPullRequest(page, sessions, {
      deploy: { id: "ferry-41", state: "queued" },
    });
    queue.entries = [deployEntry(41)];
    await expect(
      sheet.getByRole("button", { name: "Deploy", exact: true }),
    ).toHaveCount(0);
    await sheet.getByRole("link", { name: "Open the deploy" }).click();
    await expect(page).toHaveURL(/#deploys\/ferry-41$/);
    await expect(page.locator("#deploy-entry h2")).toHaveText("Timetable 41");
  },
);

base(
  "a pull request that cannot be deployed says nothing of deploys",
  async ({ page, sessions }) => {
    const { sheet } = await openPullRequest(page, sessions, {});
    await expect(sheet.locator("h2")).toHaveText("Timetable 41");
    await expect(sheet).not.toContainText(/deploy/i);
  },
);

test("on a phone the note and its button stand above the keyboard", async ({
  page,
  queue,
  isMobile,
  keptSession: { sid },
}) => {
  test.skip(!isMobile, "only a phone has such a keyboard");
  const height = 407;
  await page.setViewportSize({ width: 375, height: 667 });
  const keyboard = await PhoneKeyboard.of(page);
  queue.offers = [deployOffer(sid, 41)];
  await page.goto("/#deploys");
  await offerButton(page, 41).tap();
  await expect(field(page)).toBeFocused();
  await keyboard.leaves({ height, top: 667 - height });
  await page.clock.runFor(FRAME_MS);
  for (const part of [field(page), button(page, "Deploy")]) {
    const { top, bottom } = await keyboard.inVisibleArea(part);
    expect(top).toBeGreaterThanOrEqual(-0.5);
    expect(bottom).toBeLessThanOrEqual(height + 0.5);
  }
});
