/* The usage and the figures of the machine while the host does not answer, and when it does again. */

import type { BrowserContext, Locator, Page } from "@playwright/test";

import type { UsageReply } from "../../src/payloads";
import { openAgain, openFirst } from "./kept-page";
import { backToList } from "./navigation";
import { boardRead, poll, rowOf } from "./overview";
import { rectangleOf } from "./support/geometry";
import {
  account,
  machineReply,
  measured,
  MISSING,
  Resources,
  usageReply,
} from "./support/resources";
import {
  expect,
  testOnStandInHost as test,
  type TestSessions,
} from "./support/test";

const NOT_REACHED = "The host is not reached.";
const BOARD_READS = /^\/api\/board$/;
const SECOND = 1000;
const HOUR = 3600 * SECOND;

const ITEMS = {
  "loan-period": { kind: "decision", title: "How long is a loan?" },
};

/* Two answers of the machine. No figure of one stands in the other, nor in the usage. */
const OLD = { cpu: 37, usedGib: 6.3, session: 23, sessionGib: 1.4 };
const NEW = { cpu: 51, usedGib: 7.9, session: 29, sessionGib: 2.2 };
type Figures = typeof OLD;

const wordsOf = ({ cpu, usedGib, session, sessionGib }: Figures) => [
  `${cpu}%`,
  `${usedGib} of`,
  `${session}%`,
  `${sessionGib} GiB`,
];

const machineWith = (sid: string, figures: Figures) =>
  machineReply({
    history: [figures.cpu, figures.cpu],
    usedGib: figures.usedGib,
    sessions: [measured(sid, figures.session, figures.sessionGib)],
  });

/** Accounts that fill the strip: long names, each in use. */
const usageWith = (percent: number): UsageReply =>
  usageReply(
    ["breakwater-and-harbour", "lighthouse-keepers", "north-boathouse"].map(
      (label) =>
        account(label, {
          active: true,
          roseSecondsAgo: 30,
          fiveHour: {
            percent,
            resetsAt: new Date(Date.now() + 4.9 * HOUR).toISOString(),
          },
          sevenDay: {
            percent: 8,
            resetsAt: new Date(Date.now() + 160 * HOUR).toISOString(),
          },
        }),
    ),
  );

/** The one part that tells of the usage and the machine: a desk's strip or a phone's line. */
const partOf = (page: Page, isMobile: boolean) =>
  page.locator(isMobile ? "#usage-line" : "#usage-strip");

const rowFigure = (page: Page, sid: string) =>
  page.locator(`[id="tab-${sid}"] .session-figure`);

const headFigure = (page: Page, isMobile: boolean) =>
  page.locator(isMobile ? "#phone-bar .head-figure" : "#session .head-figure");

/** Which of the figures the page shows or says anywhere. */
const inSight = (page: Page, figures: Figures) =>
  page.evaluate((words) => {
    const texts = document.createTreeWalker(
      document.body,
      NodeFilter.SHOW_TEXT,
    );
    const found = new Set<string>();
    while (texts.nextNode()) {
      const { data, parentElement } = texts.currentNode as Text;
      if (!parentElement?.checkVisibility({ visibilityProperty: true }))
        continue;
      const text = data.replace(/\s/g, " ");
      for (const word of words) if (text.includes(word)) found.add(word);
    }
    return [...found];
  }, wordsOf(figures));

/** Tells from now on which of the figures the page has shown at any time. */
async function watchFor(page: Page, figures: Figures) {
  const seen = await page.evaluateHandle((words) => {
    const seen: string[] = [];
    new MutationObserver(() => {
      const texts = document.createTreeWalker(
        document.body,
        NodeFilter.SHOW_TEXT,
      );
      while (texts.nextNode()) {
        const { data, parentElement } = texts.currentNode as Text;
        const text = data.replace(/\s/g, " ");
        if (
          words.some((word) => text.includes(word)) &&
          parentElement?.checkVisibility({ visibilityProperty: true })
        )
          seen.push(text);
      }
    }).observe(document.body, {
      subtree: true,
      childList: true,
      characterData: true,
      attributes: true,
    });
    return seen;
  }, wordsOf(figures));
  return () => seen.jsonValue();
}

const rectanglesOf = async (parts: Locator[]) =>
  Promise.all(
    (await Promise.all(parts.map((part) => part.all())))
      .flat()
      .map(rectangleOf),
  );

/** What stands in a row of the phone's line, in the order it is in. */
const PARTS_OF_ROW =
  ":scope > .usage-name, :scope > .usage-values > :not(.visually-hidden)";

/** The parts of the row follow one another within it, and the last of them holds what it says. */
async function expectSideBySideWithin(row: Locator) {
  const room = await rectangleOf(row);
  let end = room.left;
  for (const { left, right } of await rectanglesOf([
    row.locator(PARTS_OF_ROW),
  ])) {
    expect(left).toBeGreaterThanOrEqual(end);
    end = right;
  }
  expect(end).toBeLessThanOrEqual(room.right);
  expect(
    await row
      .locator(".usage-rest")
      .evaluate((rest) => rest.scrollWidth - rest.clientWidth),
  ).toBe(0);
}

/** The state's line and its parts as they lie under the title of the session. The page's note, which
 * says that the host is away, stands over both and takes them down with it. */
async function stateLineUnderTitle(page: Page) {
  const title = await rectangleOf(page.locator("#session h1"));
  const line = await rectangleOf(page.locator("#session .state-line"));
  return {
    title: { left: title.left, width: title.width, height: title.height },
    line: {
      ...line,
      top: line.top - title.top,
      bottom: line.bottom - title.top,
    },
  };
}

/** The part says that the host is not reached, in sight and once for a screen reader, and no more. */
async function expectSaysNotReached(part: Locator) {
  await expect(part.locator(".usage-words")).toHaveText([NOT_REACHED]);
  await expect(part.locator(".usage-words")).toBeVisible();
  await expect(part).toHaveAccessibleName(`Usage. ${NOT_REACHED}`);
  const room = await rectangleOf(part);
  const words = await rectangleOf(part.locator(".usage-words"));
  expect(words.top).toBeGreaterThanOrEqual(room.top);
  expect(words.bottom).toBeLessThanOrEqual(room.bottom);
  expect(words.left).toBeGreaterThanOrEqual(room.left);
  expect(words.left + words.width).toBeLessThanOrEqual(room.left + room.width);
}

/** Two sessions of which the first has figures, on a page that the device then keeps. */
async function openWithFigures(
  context: BrowserContext,
  sessions: TestSessions,
  usage: UsageReply = usageWith(62),
) {
  const [first] = await sessions.addAll([
    {
      title: "Restocking the travelling shelf of the branch on the hill",
      items: ITEMS,
    },
    {},
  ]);
  const { sid } = first!;
  const resources = await Resources.answerWithHost(context, {
    usage,
    machine: machineWith(sid, OLD),
  });
  const { page } = await openFirst(context, `/#${sid}`);
  return { page, sid, resources };
}

for (const where of ["the list", "a session"] as const)
  test(`the figures go with the host and new ones come with it, and nothing beside ${where} moves`, async ({
    context,
    host,
    sessions,
    isMobile,
  }) => {
    test.skip(!isMobile && where === "a session", "a desk shows both at once");
    const { page, sid, resources } = await openWithFigures(context, sessions);
    const onList = !isMobile || where === "the list";
    const inSession = !isMobile || where === "a session";
    if (isMobile && onList) await backToList(page);
    const part = partOf(page, isMobile);
    const expectFigures = async ({ cpu, session }: Figures, usage: string) => {
      if (onList) {
        await expect(part).toContainText(`${cpu}%`);
        await expect(part).toContainText(usage);
        await expect(rowFigure(page, sid)).toContainText(`${session}%`);
      }
      if (inSession)
        await expect(headFigure(page, isMobile)).toContainText(`${session}%`);
    };
    await expectFigures(OLD, "62%");

    /* A desk's strip has no rows: there these find nothing. */
    const rows = part.locator(".usage-row");
    const accountRow = rows.first();
    const standing = async () => ({
      list: onList
        ? await rectanglesOf([
            part,
            rows,
            page.locator("#tabs [id^='tab-']"),
            page.locator("#tabs .grouped-title"),
          ])
        : null,
      account: onList
        ? await rectanglesOf([
            part.locator(
              ".usage-name:not(.usage-host), .usage-active, .usage-windows, .usage-bar",
            ),
            accountRow.locator(PARTS_OF_ROW),
          ])
        : null,
      bar:
        inSession && isMobile
          ? await rectangleOf(page.locator("#phone-bar"))
          : null,
      head: isMobile ? null : await stateLineUnderTitle(page),
    });
    /* On a phone the age takes the place of the count of the other accounts and is wider, which
       narrows the column of the names: within the account's row, and only there, `left`, `right`
       and `width` may differ. */
    const comparedWhileAway = ({
      account,
      ...others
    }: Awaited<ReturnType<typeof standing>>) => ({
      ...others,
      account: isMobile
        ? account?.map(({ top, bottom, height }) => ({ top, bottom, height }))
        : account,
    });
    const before = await standing();
    if (isMobile && onList) await expectSideBySideWithin(accountRow);

    host.stop();
    await poll(page);
    await expect.poll(() => inSight(page, OLD)).toEqual([]);
    expect(comparedWhileAway(await standing()), "the host is away").toEqual(
      comparedWhileAway(before),
    );
    if (isMobile && onList) await expectSideBySideWithin(accountRow);
    if (onList) await expect(part).not.toContainText(NOT_REACHED);
    const asked = { ...resources.asked };
    await page.clock.runFor(30 * SECOND);
    expect(resources.asked).toEqual(asked);

    resources.usage = usageWith(71);
    resources.machine = machineWith(sid, NEW);
    const oldSeen = await watchFor(page, OLD);
    host.start();
    await poll(page);
    await expectFigures(NEW, "71%");
    expect(await oldSeen()).toEqual([]);
    expect(resources.asked.usage).toBe(asked.usage + 1);
    expect(await standing(), "the host is back").toEqual(before);
  });

/** The usage part of a page that has its answer, and the ages of it: those on the strip or the line,
 *  and those in the view of all usage. The page's clock stands. */
async function openForAges(
  context: BrowserContext,
  sessions: TestSessions,
  isMobile: boolean,
) {
  const { page, resources } = await openWithFigures(context, sessions);
  if (isMobile) await backToList(page);
  const part = partOf(page, isMobile);
  await expect(part).toContainText("62%");
  await page.clock.pauseAt(Date.now() + 60_000);
  /* The phone's line has the age in the place of the count of the other accounts. Not the whole
     part, whose unseen words tell that the use rose just now. */
  const age = /just\snow|\sago/;
  const onPart = part
    .locator(isMobile ? ".usage-rest" : ".usage-age")
    .filter({ hasText: age });
  const inView = page
    .locator("#usage-details .usage-age")
    .filter({ hasText: age });
  return { page, resources, part, onPart, inView };
}

test("the usage tells its age while the host is away, and no more once it is back", async ({
  context,
  host,
  sessions,
  isMobile,
}) => {
  const { page, part, onPart, inView } = await openForAges(
    context,
    sessions,
    isMobile,
  );
  await expect(onPart).toHaveCount(0);

  host.stop();
  await poll(page);
  await expect(onPart.first()).toBeVisible();
  await page.clock.fastForward("05:00");
  await page.clock.runFor(30 * SECOND);
  await expect(onPart.first()).toHaveText(/[5-9]\smin\sago/);
  await part.click();
  await expect(inView.first()).toHaveText(/[5-9]\smin\sago/);
  await page.clock.fastForward("05:00");
  await page.clock.runFor(30 * SECOND);
  await expect(inView.first()).toHaveText(/1\d\smin\sago/);
  await expect(onPart.first()).toHaveText(/1\d\smin\sago/);

  const read = boardRead(page);
  host.start();
  await poll(page);
  await read;
  /* The page's clock stands: the request that the return brings waits for it. */
  await page.clock.runFor(SECOND);
  await expect(inView).toHaveCount(0);
  await expect(onPart).toHaveCount(0);
});

test("the age stays after the host is back until the usage is answered anew", async ({
  context,
  host,
  sessions,
  isMobile,
}) => {
  const { page, resources, onPart } = await openForAges(
    context,
    sessions,
    isMobile,
  );
  host.stop();
  await poll(page);
  await expect(onPart.first()).toBeVisible();

  const release = host.hold(/\/api\/usage$/);
  const asked = resources.asked.usage;
  const read = boardRead(page);
  host.start();
  await poll(page);
  await read;
  await expect(page.locator("#host-away")).toBeHidden();
  /* The page's clock stands: the request that the return brings waits for it. The page has then
     heard of its host again, and nothing of the usage. */
  await page.clock.runFor(SECOND);
  await expect.poll(() => resources.asked.usage).toBeGreaterThan(asked);
  await expect(onPart.first()).toBeVisible();

  release();
  await expect(onPart).toHaveCount(0);
});

test("a proxy's 404 in the host's place does not outlast the host's return", async ({
  context,
  host,
  sessions,
  isMobile,
}) => {
  const { page, sid, resources } = await openWithFigures(context, sessions);
  if (isMobile) await backToList(page);
  const part = partOf(page, isMobile);
  await expect(part).toContainText("37%");

  /* The machine's is there before the page learns that the host is away. */
  resources.machine = MISSING;
  await page.clock.runFor(5 * SECOND);
  await expect.poll(() => inSight(page, OLD)).toEqual([]);
  resources.withoutHost = MISSING;
  host.stop();
  await poll(page);
  await page.clock.runFor(70 * SECOND);
  await expect(part).toBeVisible();

  resources.usage = usageWith(71);
  resources.machine = machineWith(sid, NEW);
  host.start();
  await poll(page);
  await expect(part).toContainText("71%");
  await expect(part).toContainText("51%");
  await expect(rowFigure(page, sid)).toContainText("29%");
});

test("with the usage off, the place of the machine's figures says that the host is not reached, and keeps its room", async ({
  context,
  host,
  sessions,
  isMobile,
}) => {
  const { page, sid, resources } = await openWithFigures(context, sessions, {
    enabled: false,
  });
  if (isMobile) await backToList(page);
  const part = partOf(page, isMobile);
  await expect(part).toContainText("37%");
  const standing = () =>
    rectanglesOf([part, page.locator("#tabs [id^='tab-']")]);
  const before = await standing();

  host.stop();
  await poll(page);
  await expectSaysNotReached(part);
  expect(await inSight(page, OLD)).toEqual([]);
  expect(await standing(), "the host is away").toEqual(before);

  resources.machine = machineWith(sid, NEW);
  host.start();
  await poll(page);
  await expect(part).toContainText("51%");
  await expect(part).not.toContainText(NOT_REACHED);
  expect(await standing(), "the host is back").toEqual(before);
});

test("a page started from the device asks for no figures before the first read, says when the host is not reached, and moves nothing", async ({
  context,
  host,
  sessions,
  isMobile,
}) => {
  const first = await openWithFigures(context, sessions);
  const { sid, resources } = first;
  await expect(headFigure(first.page, isMobile)).toContainText("23%");
  await first.page.close();
  const asked = { ...resources.asked };
  resources.machine = machineWith(sid, NEW);
  const release = host.hold(BOARD_READS);

  const { page } = await openAgain(context, `/#${sid}`);
  await expect(rowOf(page, "loan-period")).toBeVisible();
  if (isMobile) await backToList(page);
  const part = partOf(page, isMobile);
  await expect(part).toBeVisible();
  const standing = () =>
    rectanglesOf([
      part,
      page.locator("#tabs [id^='tab-']"),
      page.locator("#tabs .grouped-title"),
    ]);
  const before = await standing();
  const expectNone = async () => {
    expect(await inSight(page, OLD)).toEqual([]);
    expect(await inSight(page, NEW)).toEqual([]);
    expect(resources.asked).toEqual(asked);
  };
  await page.clock.runFor(5 * SECOND);
  await expectNone();
  await expect(part, "the board is being read").toHaveText("Usage.");

  host.stop();
  release();
  await poll(page);
  await expect(page.locator(isMobile ? "#bar-away" : "#note")).toBeVisible();
  await page.clock.runFor(70 * SECOND);
  await expectNone();
  await expectSaysNotReached(part);
  expect(await standing(), "the host is away").toEqual(before);

  const size = page.viewportSize()!;
  await page.setViewportSize({ ...size, width: isMobile ? 320 : 900 });
  await expectSaysNotReached(part);
  expect((await rectangleOf(part)).height, "at the narrowest").toBe(
    before[0]!.height,
  );
  await page.setViewportSize(size);

  host.start();
  await poll(page);
  await expect(part).toContainText("62%");
  await expect(part).toContainText("51%");
  await expect(part).not.toContainText(NOT_REACHED);
  await expect(rowFigure(page, sid)).toContainText("29%");
  expect(resources.asked.usage).toBe(asked.usage + 1);
  expect(await standing(), "the figures are there").toEqual(before);
});

test("the open view of the usage and the machine stays, says why it has no figures, and has them back with the host", async ({
  context,
  host,
  sessions,
  isMobile,
}) => {
  const { page, sid, resources } = await openWithFigures(context, sessions);
  if (isMobile) await backToList(page);
  await partOf(page, isMobile).click();
  const details = page.locator("#usage-details");
  const now = details.locator(".usage-now");
  const use = details.locator(".usage-section", { hasText: "Sessions by use" });
  await expect(now).toHaveText(["37% now", "39% now"]);
  await expect(use).toContainText("23%");
  /* With the section below the plots, whose height keeps the reader's place in the view. */
  const boxes = () => rectanglesOf([details.locator(".usage-plot-box"), use]);
  const before = await boxes();

  host.stop();
  await poll(page);
  await expect(details.locator(".usage-plot-words")).toHaveText([
    NOT_REACHED,
    NOT_REACHED,
  ]);
  await expect(details).toBeVisible();
  await expect(details.locator(".usage-plot .visually-hidden")).toHaveText([
    `CPU: ${NOT_REACHED} `,
    `Memory: ${NOT_REACHED} `,
  ]);
  await expect(now).toHaveCount(0);
  await expect(details.getByText("measuring")).toHaveCount(0);
  await expect(use.locator(".usage-quiet")).toHaveText(NOT_REACHED);
  await expect(use.locator(".usage-uses")).toBeHidden();
  expect(await inSight(page, OLD)).toEqual([]);
  expect(await boxes(), "the host is away").toEqual(before);

  resources.machine = machineWith(sid, NEW);
  host.start();
  await poll(page);
  await expect(now).toHaveText(["51% now", "49% now"]);
  await expect(details.locator(".usage-plot-words")).toHaveCount(0);
  await expect(use).toContainText("29%");
  expect(await boxes(), "the host is back").toEqual(before);

  await page.goBack();
  await expect(details).toBeHidden();
  await expect(partOf(page, isMobile)).toBeVisible();
});
