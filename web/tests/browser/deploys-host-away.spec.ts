/* What the place Deploys shows and refuses while the host does not answer. */

import type { BrowserContext, Locator, Page } from "@playwright/test";

import { changeSession } from "./board-replies";
import { deployEntry, deployOffer, DeployQueue, pullUrl } from "./deploy-queue";
import { expectHeld, openAgain, openFirst } from "./kept-page";
import { backButton, backToList } from "./navigation";
import { poll } from "./overview";
import { rectangleOf } from "./support/geometry";
import type { StandInHost } from "./support/stand-in-host";
import { expect, testOnStandInHost } from "./support/test";

const test = testOnStandInHost.extend<{ queue: DeployQueue }>({
  queue: async ({ context }, use) => {
    await use(await DeployQueue.of(context));
  },
});

const BOARD_READS = /^\/api\/board$/;
const BEING_READ = "The board is being read.";
const NOT_REACHED = "The host is not reached.";

const place = (page: Page) => page.locator("#deploys-place");
const entrySheet = (page: Page) => page.locator("#deploy-entry");
const form = (page: Page) => page.locator("#deploy-form");
const entryButton = (page: Page, number: number) =>
  page.locator(`#deploy-row-ferry-${number}`);
const entryRow = (page: Page, number: number) =>
  place(page).locator("li", { has: entryButton(page, number) });
const button = (within: Locator, name: string) =>
  within.getByRole("button", { name, exact: true });
/** What stands in place of a queue. */
const instead = (page: Page) =>
  place(page).locator(".deploys-queue > .items-empty");
const refusals = (page: Page) => page.locator(".unsaved:visible");

function stop(host: StandInHost, queue: DeployQueue): void {
  queue.away = true;
  host.stop();
}

function start(host: StandInHost, queue: DeployQueue): void {
  queue.away = false;
  host.start();
}

/** Presses a held control with the pointer and with the keyboard. */
async function forcePress(control: Locator): Promise<void> {
  await control.click({ force: true });
  await control.press("Enter");
}

/** Fills the queue with an entry for each press there is. */
function fill(queue: DeployQueue, sid: string): void {
  const waiting = { section: "waiting" } as const;
  queue.hub = {
    state: "none",
    needing: 0,
    canStart: true,
    toAccept: { sid, title: "Harbour" },
  };
  queue.entries = [
    deployEntry(41, {
      ...waiting,
      waits: "held",
      state: "deploying",
      hold: { before: "the production deploy", since: "2026-03-02T09:20:00Z" },
      can: ["go_on"],
    }),
    deployEntry(42, {
      ...waiting,
      waits: "note_unread",
      state: "requested",
      note: { text: "wait for my signal", at: "2026-03-02T09:00:00Z" },
      can: ["note"],
    }),
    deployEntry(43, {
      ...waiting,
      waits: "failed",
      state: "failed",
      can: ["deploy_again", "give_up"],
    }),
    deployEntry(44, {
      state: "requested",
      can: ["note", "resend", "call_off"],
    }),
  ];
  queue.offers = [deployOffer(sid, 45)];
}

test("the presses of the place are held while the host is away, and one press sends once after that", async ({
  context,
  host,
  queue,
  sessions,
}) => {
  const { sid } = await sessions.add();
  fill(queue, sid);
  const { page } = await openFirst(context, "/#deploys");
  await expect(entryButton(page, 41)).toBeVisible();
  const reads = queue.reads;

  stop(host, queue);
  await poll(page);
  const goOn = button(entryRow(page, 41), "Go on");
  await expectHeld(goOn);
  const words = await place(page).innerText();
  for (const held of [
    goOn,
    page.locator("#deploys-start-hub"),
    page.locator("#deploys-accept-hub"),
    button(entryRow(page, 42), "Deploy without the note"),
  ]) {
    await expectHeld(held);
    await forcePress(held);
  }
  expect(await place(page).innerText()).toBe(words);
  for (const opens of [
    button(entryRow(page, 43), "Deploy again"),
    button(place(page), "Deploy ferry-times#45"),
  ])
    await expect(opens).toBeEnabled();

  await button(entryRow(page, 43), "Give up").click();
  const giveUp = button(entryRow(page, 43), "Give up ferry-times#43?");
  await expectHeld(giveUp);
  await forcePress(giveUp);
  await expect(giveUp).toBeVisible();
  await expect(refusals(page)).toHaveCount(0);
  expect(queue.sent).toEqual([]);
  expect(queue.reads, "nothing is read while the host is away").toBe(reads);

  start(host, queue);
  await poll(page);
  await expect(goOn).toBeEnabled();
  await expect(giveUp).toBeEnabled();
  await queue.read();
  expect(queue.sent, "nothing is sent by itself").toEqual([]);

  await goOn.click();
  await expect
    .poll(() => queue.sent)
    .toEqual([{ path: "/api/deploys/ferry-41/go-on", body: {} }]);
  await queue.read();
  expect(queue.sent).toHaveLength(1);
});

test("a note typed in an entry's sheet stays there while the host is away, and is saved once after that", async ({
  context,
  host,
  queue,
  sessions,
}) => {
  const { sid } = await sessions.add();
  fill(queue, sid);
  const { page } = await openFirst(context, "/#deploys");
  await entryButton(page, 44).click();
  const sheet = entrySheet(page);

  stop(host, queue);
  await poll(page);
  await expectHeld(button(sheet, "Send again"));
  await button(sheet, "Add a note").click();
  const field = sheet.getByLabel("Note for the hub");
  await field.fill("before noon");
  const save = button(sheet, "Save note");
  await button(sheet, "Call off").click();
  const callOff = button(sheet, "Call off ferry-times#44?");
  for (const held of [save, button(sheet, "Send again"), callOff]) {
    await expectHeld(held);
    await forcePress(held);
  }
  await expect(field).toHaveValue("before noon");
  await expect(field).toBeEnabled();
  await expect(callOff).toBeVisible();
  await expect(refusals(page)).toHaveCount(0);
  expect(queue.sent).toEqual([]);

  start(host, queue);
  await poll(page);
  await expect(save).toBeEnabled();
  await expect(field).toHaveValue("before noon");
  await queue.read();
  expect(queue.sent, "nothing is sent by itself").toEqual([]);

  await save.click();
  await expect(field).toHaveCount(0);
  await queue.read();
  expect(queue.sent).toEqual([
    { path: "/api/deploys/ferry-44/note", body: { note: "before noon" } },
  ]);
});

test("the form for a deploy stays open with its note while the host is away, and is sent once after that", async ({
  context,
  host,
  queue,
  sessions,
}) => {
  const { sid } = await sessions.add();
  fill(queue, sid);
  const { page } = await openFirst(context, "/#deploys");
  await expect(entryButton(page, 41)).toBeVisible();

  stop(host, queue);
  await poll(page);
  const underWay = page.locator("#deploys-under-way li");
  const before = await underWay.count();
  await button(place(page), "Deploy ferry-times#45").click();
  const field = form(page).getByRole("textbox");
  await field.fill("after lunch");
  const submit = button(form(page), "Deploy");
  await expectHeld(submit);
  await forcePress(submit);
  await expect(form(page)).toBeVisible();
  await expect(field).toHaveValue("after lunch");
  await expect(refusals(page)).toHaveCount(0);
  expect(await underWay.count(), "no entry appears").toBe(before);
  expect(queue.sent).toEqual([]);

  start(host, queue);
  await poll(page);
  await expect(submit).toBeEnabled();
  await expect(field).toHaveValue("after lunch");
  await queue.read();
  expect(queue.sent, "nothing is sent by itself").toEqual([]);

  await submit.click();
  await expect(form(page)).toBeHidden();
  await queue.read();
  expect(queue.sent).toEqual([
    {
      path: "/api/deploy-requests",
      body: { url: pullUrl(45), note: "after lunch" },
    },
  ]);
});

const TIMED = [
  {
    where: "a row",
    address: "/#deploys",
    of: (page: Page) => entryRow(page, 41),
    running: ".deploy-steps .visually-hidden",
  },
  {
    where: "the sheet of an entry",
    address: "/#deploys/ferry-41",
    of: entrySheet,
    running: ".deploy-read-run li .hint",
  },
];

for (const { where, address, of, running } of TIMED)
  test(`a time left and a running step of ${where} stand still while the host is away, and go on after`, async ({
    context,
    host,
    queue,
    sessions,
  }) => {
    await sessions.add();
    const startedAt = new Date(Date.now() - 40_000).toISOString();
    queue.entries = [
      deployEntry(41, {
        state: "deploying",
        eta: new Date(Date.now() + 20 * 60_000).toISOString(),
        runs: [
          {
            name: "Deploy",
            jobs: [{ name: "Ship", state: "running", startedAt }],
          },
        ],
      }),
    ];
    const { page } = await openFirst(context, address);
    const left = of(page).locator(".deploy-left");
    const steps = of(page).locator(running);
    await expect(left).toBeVisible();
    await page.clock.pauseAt(Date.now() + 60_000);
    await poll(page);

    stop(host, queue);
    await poll(page);
    await expectHeld(page.locator("#deploys-start-hub"));
    const said = async () => [
      await left.textContent(),
      await steps.textContent(),
    ];
    const atReading = await said();

    await page.clock.fastForward("05:00");
    await page.clock.runFor(30_000);
    expect(await said(), "minutes later").toEqual(atReading);

    start(host, queue);
    await poll(page);
    await expect(left).not.toHaveText(atReading[0]!);
    await expect(steps).not.toHaveText(atReading[1]!);
  });

/** Leaves on the device what a page at the deploys keeps there. */
async function keepDeploys(
  context: BrowserContext,
  queue: DeployQueue,
): Promise<void> {
  queue.entries = [deployEntry(41), deployEntry(42)];
  const { page } = await openFirst(context, "/#deploys");
  await expect(entryButton(page, 41)).toBeVisible();
  await page.close();
}

test("a page that starts from the device at the deploys shows the place at once, and the queue when the host answers", async ({
  context,
  host,
  queue,
  sessions,
}) => {
  await sessions.add();
  await keepDeploys(context, queue);
  const reads = queue.reads;
  const release = host.hold(BOARD_READS);

  const { page, loads } = await openAgain(context, "/#deploys");
  await expect(instead(page)).toHaveText(BEING_READ);
  await expect(page).toHaveURL(/#deploys$/);
  expect(queue.reads, "not asked while the board is read").toBe(reads);

  stop(host, queue);
  await expect(instead(page)).toHaveText(NOT_REACHED);
  release();
  await poll(page);
  await expect(instead(page)).toHaveText(NOT_REACHED);
  await expect(page.locator("#deploys-failed")).toHaveCount(0);
  await expect(page).toHaveURL(/#deploys$/);
  expect(queue.reads, "not asked while the host is away").toBe(reads);

  start(host, queue);
  await poll(page);
  await expect(entryButton(page, 41)).toBeVisible();
  await expect(page).toHaveURL(/#deploys$/);
  await queue.read();
  expect(queue.reads, "read once").toBe(reads + 1);
  expect(loads()).toBe(1);
});

/** Where Back leads from the sheet, and how long the history was before that. */
async function leaveByBack(page: Page) {
  await expect(entrySheet(page)).toBeVisible();
  const length = await page.evaluate(() => history.length);
  await page.goBack();
  await expect(entrySheet(page)).toBeHidden();
  return { length, address: page.url() };
}

test("a page that starts from the device at an entry opens its sheet once the queue is read, one step in the history", async ({
  context,
  host,
  queue,
  sessions,
}) => {
  await sessions.add();
  queue.entries = [deployEntry(41), deployEntry(42)];
  const first = await openFirst(context, "/#deploys/ferry-41");
  const withHost = await leaveByBack(first.page);
  await first.page.close();
  const release = host.hold(BOARD_READS);

  const { page } = await openAgain(context, "/#deploys/ferry-41");
  await expect(instead(page)).toHaveText(BEING_READ);
  stop(host, queue);
  release();
  await expect(instead(page)).toHaveText(NOT_REACHED);
  await expect(page).toHaveURL(/#deploys\/ferry-41$/);
  await expect(entrySheet(page)).toBeHidden();

  start(host, queue);
  queue.unreadable = "the queue is damaged";
  await poll(page);
  await expect(page.locator("#deploys-failed")).toBeVisible();
  await expect(instead(page)).toHaveCount(0);
  await expect(page).toHaveURL(/#deploys\/ferry-41$/);

  queue.unreadable = "";
  await poll(page);
  await expect(entrySheet(page).locator("h2")).toHaveText("Timetable 41");
  expect(await leaveByBack(page)).toEqual(withHost);
});

const READ_ANEW = "Read anew";

test("the entry of the deploys in the list opens the place over the kept board, and the first read moves nothing", async ({
  context,
  host,
  isMobile,
  sessions,
}) => {
  const { sid } = await sessions.add();
  let title: string | null = null;
  const queue = await DeployQueue.of(context, (reply) => {
    if (title) changeSession(reply, sid, { displayedTitle: title });
  });
  await keepDeploys(context, queue);
  title = READ_ANEW;
  const release = host.hold(BOARD_READS);

  const { page } = await openAgain(context, `/#${sid}`);
  if (isMobile) await backToList(page);
  const row = page.locator("#tab-deploys");
  const session = page.locator(`[id="tab-${sid}"]`);
  await expect(row).toContainText("2 under way");
  await row.click();
  await expect(instead(page)).toHaveText(BEING_READ);
  await expect(page).toHaveURL(/#deploys$/);
  if (isMobile) {
    await backButton(page).click();
    await expect(row).toBeVisible();
  }
  const boxes = async () => ({
    list: await rectangleOf(page.locator("#tabs")),
    row: await rectangleOf(row),
    session: await rectangleOf(session),
  });
  await expect(session).not.toContainText(READ_ANEW);
  const before = await boxes();

  release();
  await expect(session).toContainText(READ_ANEW);
  await expect(row).toContainText("2 under way");
  expect(await boxes()).toEqual(before);
});

test("the entry of the deploys on the rail opens the place while the host is away, and stays where it is", async ({
  context,
  host,
  isMobile,
  queue,
  sessions,
}) => {
  test.skip(isMobile, "a phone has no rail");
  const { sid } = await sessions.add();
  queue.entries = [deployEntry(41)];
  const first = await openFirst(context, `/#${sid}`);
  await first.page.locator("#sessions-close").click();
  const entry = (page: Page) => page.locator("#rail-tab-deploys");
  await expect(entry(first.page)).toBeVisible();
  await first.page.close();
  stop(host, queue);

  const { page } = await openAgain(context, `/#${sid}`);
  const before = await rectangleOf(entry(page));
  await entry(page).click();
  await expect(instead(page)).toHaveText(NOT_REACHED);

  start(host, queue);
  await poll(page);
  await expect(entryButton(page, 41)).toBeVisible();
  expect(await rectangleOf(entry(page))).toEqual(before);
});
