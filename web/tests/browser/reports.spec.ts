import type { Locator, Page } from "@playwright/test";

import { BoardReplies, changeSession } from "./board-replies";
import { backToList, openPlace } from "./navigation";
import {
  boardRead,
  closeSheet,
  holdSaves,
  listsScroller,
  openedSheet,
  openItem,
  poll,
  rowOf,
  scrollRowTo,
} from "./overview";
import { isAmber } from "./support/amber";
import { rectangleOf, scrollOf } from "./support/geometry";
import { expect, test } from "./support/test";
import { useWideFont } from "./support/wide-font";

const LOAN_PERIOD = {
  kind: "decision",
  title: "How long may a member keep a borrowed book?",
  options: [{ label: "Three weeks" }, { label: "Four weeks" }],
  order: 1,
};

const report = (title: string, body: string, more = {}) => ({
  kind: "report",
  title,
  body,
  ...more,
});

const COLUMNS = [
  "Branch",
  "Members",
  "First run",
  "Second run",
  "Letters",
  "Refunds",
  "Complaints",
  "Apologies",
  "Follow-up",
  "Checked by",
  "Checked at",
  "Remarks",
];

const tableLine = (cells: string[]) => `| ${cells.join(" | ")} |`;

const SCRIPT = '<script>document.title = "taken over"</script>';
const SCRIPT_LINK = "[open the log](javascript:alert(1))";
const LOG = "https://example.org/runs/renewals";

const EVERY_BLOCK = `# Renewal reminders went out twice

The nightly job ran **two times** after the restore, so some members got the same letter *twice*. Nobody lost a loan.

## What was affected

- 42 members of the harbour branch
- the reading room
  - its two public screens

1. The job was started by hand.
2. The timer ran it again.

\`\`\`
renew --branch harbour --since 2026-03-04 --dry-run --report /var/tmp/renewals/harbour-first-and-second-run.csv --verbose
\`\`\`

${tableLine(COLUMNS)}
${tableLine(COLUMNS.map(() => "---"))}
${tableLine(COLUMNS.map((_, index) => `entry ${index + 1}`))}

${SCRIPT}
<img src="tag-from-report.png">
![cover](picture-from-report.png)
${SCRIPT_LINK}

The job's page is [the run log](${LOG}).

${Array.from({ length: 30 }, (_, index) => `Letter batch ${index + 1} was checked at the desk.`).join("\n\n")}`;

const toRead = (page: Page) => page.locator("#items-reports");
const tabOf = (page: Page, sid: string) => page.locator(`[id="tab-${sid}"]`);

async function expectNoSidewaysScrolling(
  page: Page,
  ...more: string[]
): Promise<void> {
  for (const scroller of ["html", "#page-pane", "#main-scroll", ...more]) {
    const { width, visibleWidth } = await scrollOf(page.locator(scroller));
    expect(width, `the width of ${scroller}`).toBeLessThanOrEqual(visibleWidth);
  }
}

/** `inner` lies within `outer`, to the pixel. */
async function expectWithin(inner: Locator, outer: Locator): Promise<void> {
  const [part, room] = [await rectangleOf(inner), await rectangleOf(outer)];
  expect(part.width).toBeGreaterThan(0);
  expect(part.left).toBeGreaterThanOrEqual(room.left - 1);
  expect(part.right).toBeLessThanOrEqual(room.right + 1);
  expect(part.top).toBeGreaterThanOrEqual(room.top - 1);
  expect(part.bottom).toBeLessThanOrEqual(room.bottom + 1);
}

async function expectFingerSize(
  sheet: Locator,
  ...buttons: string[]
): Promise<void> {
  for (const name of buttons) {
    const { height } = await rectangleOf(sheet.getByRole("button", { name }));
    expect(height, `the height of ${name}`).toBeGreaterThanOrEqual(44);
  }
}

test("an unread report is read whole in its sheet, with its buttons in sight all the way", async ({
  page,
  sessions,
}, { project }) => {
  const { sid } = await sessions.add({
    items: {
      "loan-period": LOAN_PERIOD,
      renewals: report("Two reminders per member", EVERY_BLOCK, {
        tone: "warning",
        order: 1,
      }),
      /* Room to scroll: the row read is not the last one. */
      ...Object.fromEntries(
        Array.from({ length: 20 }, (_, index) => [
          `later-${index + 1}`,
          report(`Later note ${index + 1}`, "Nothing to add.", { order: 2 }),
        ]),
      ),
    },
  });
  const requested: string[] = [];
  page.on("request", (request) => requested.push(request.url()));
  await page.goto(`/#${sid}`);
  const row = rowOf(page, "renewals");

  await expect(toRead(page).locator('[data-item="renewals"]')).toBeVisible();
  const tops = [];
  for (const part of [rowOf(page, "loan-period"), toRead(page)])
    tops.push((await rectangleOf(part)).top);
  expect(tops).toEqual([...tops].sort((one, other) => one - other));
  await expectNoSidewaysScrolling(page);

  /* Well under the list's top edge, where opening the row has nothing to scroll into sight. */
  const lists = listsScroller(page, project.name);
  await scrollRowTo(lists, row, (await rectangleOf(lists)).top + 120);
  const { top } = await rectangleOf(row);
  const sheet = await openItem(page, "renewals");
  const text = sheet.locator(".report-text");
  const code = text.locator("pre");
  const table = text.getByRole("region", { name: "Table" });
  await expect(sheet.locator(".warning-mark")).toHaveText("Warning");
  if (project.name === "phone")
    await expectFingerSize(sheet, "Got it", "Reply…");

  const content = sheet.locator(".pane-body");
  const gotIt = sheet.getByRole("button", { name: "Got it" });
  const atStart = await rectangleOf(gotIt);
  await content.evaluate((element) =>
    element.scrollTo({ top: element.scrollHeight, behavior: "instant" }),
  );
  expect((await scrollOf(content)).top).toBeGreaterThan(0);
  await expect(text.getByText("Letter batch 30")).toBeInViewport();
  await expect(gotIt).toBeInViewport({ ratio: 1 });
  expect(await rectangleOf(gotIt)).toEqual(atStart);

  await expect(text.locator("h3")).toHaveText(
    "Renewal reminders went out twice",
  );
  await expect(text.locator("h4")).toHaveText("What was affected");
  await expect(text.locator("strong")).toHaveText("two times");
  await expect(text.locator("em")).toHaveText("twice");
  await expect(text.locator("ul ul li")).toHaveText("its two public screens");
  await expect(text.locator("ol li")).toHaveCount(2);
  await expect(table.getByRole("columnheader")).toHaveText(COLUMNS);

  for (const block of [code, table]) {
    const { width, visibleWidth } = await scrollOf(block);
    expect(width).toBeGreaterThan(visibleWidth);
  }
  await expectNoSidewaysScrolling(page, "#opened-row .pane-body");

  await expect(text).toContainText(SCRIPT);
  await expect(text).toContainText('<img src="tag-from-report.png">');
  await expect(text).toContainText("![cover](picture-from-report.png)");
  await expect(text).toContainText(SCRIPT_LINK);
  await expect(text.locator("script, img, iframe")).toHaveCount(0);
  await expect(text.getByRole("link")).toHaveCount(1);
  await expect(text.getByRole("link")).toHaveAttribute("href", LOG);
  await expect(text.locator(".address")).toHaveText(`(${LOG})`);
  expect(requested.filter((url) => url.includes("from-report"))).toEqual([]);

  await closeSheet(page);
  await expect(row).toBeFocused();
  expect((await rectangleOf(row)).top).toBeCloseTo(top, 0);
});

/** A phone shows what waits in the session on the items' place, and its state in the bar. */
async function expectBarState(
  page: Page,
  count: number,
  words: string,
): Promise<void> {
  await expect(page.locator("#place-items .count")).toHaveText(String(count));
  await expect(page.locator("#bar-label")).toHaveText(words);
}

/** The state's words are never cut, however wide the machine's fonts make them. */
async function expectBarWordsInSight(page: Page): Promise<void> {
  await expectWithin(
    page.locator("#bar-label"),
    page.locator("#phone-bar .bar-text"),
  );
}

test("reports to read count with what waits, and a read one keeps its text, which is fetched when it is opened", async ({
  page,
  sessions,
}, { project }) => {
  const [{ sid, title }, { sid: onlyReports }] = await sessions.addAll([
    {
      items: {
        "loan-period": LOAN_PERIOD,
        "overdue-run": report(
          "The overdue run is through",
          "Every member with a late book got a letter.",
        ),
        "shelf-move": report("The shelves are moved", "Nothing was left over."),
      },
      turn: {
        state: "working",
        minutes: 4,
        description: "Counting the late books",
      },
    },
    {
      items: {
        "opening-hours": report("The new hours are up", "Nothing to add."),
      },
      turn: { state: "stopped", minutes: 5 },
    },
  ]);
  await page.goto(`/#${sid}`);
  const head = page.locator("#session");
  const listed = tabOf(page, sid);

  /* Reports alone make a count, and change nothing of the state. */
  const other = tabOf(page, onlyReports);
  await expect(other.locator(".count")).toHaveText("1");
  await expect(other.locator(".line-part")).toHaveText([
    "1 to read",
    /^Your turn for\s\d+\smin$/,
  ]);
  await expect(other.locator(".count-mark")).toHaveAttribute(
    "title",
    "To read",
  );
  await expect(other.locator(".count-mark")).toHaveAttribute(
    "aria-label",
    "1 to read",
  );
  expect(await isAmber(other.locator(".count")), "a count to read").toBe(false);
  await expect(other.locator(".grouped-mark")).toHaveClass(/\bidle\b/);
  await expect(page.locator("#sessions-running").locator(other)).toHaveCount(1);
  await expect(other).not.toHaveAttribute("data-waiting");
  if (project.name === "phone") {
    await expect(page.locator("#sessions-back .count")).toHaveCount(0);
    await page.goto(`/#${onlyReports}`);
    await expectBarState(page, 1, "Your turn");
    await expectBarWordsInSight(page);
    const placeCount = page.locator("#place-items .count");
    expect(await isAmber(placeCount), "a place's count to read").toBe(false);
    await page.goto(`/#${sid}`);
    await expectBarState(page, 3, "Claude is working");
    expect(await isAmber(placeCount), "a place's count that waits").toBe(true);
  } else {
    await page.goto(`/#${onlyReports}`);
    await expect(head.locator(".state-label .line-part")).toHaveText([
      /^Your turn for\s\d+\smin$/,
    ]);
    await page.goto(`/#${sid}`);
  }

  const amber = listed.locator(".count");
  await expect(amber).toHaveAttribute("title", "Needs you · 2 to read");
  await expect(amber).toHaveAttribute(
    "aria-label",
    "3 in all: 1 needs you, 2 to read",
  );
  expect(await isAmber(amber), "a count with a decision in it").toBe(true);
  const expectNumbers = async (count: number, unreadCount: number) => {
    const read = unreadCount ? `${unreadCount} to read` : "";
    const needing = `${count - unreadCount} ${count - unreadCount === 1 ? "needs" : "need"} you`;
    await expect(listed.locator(".count")).toHaveText(String(count));
    await expect(listed.locator(".line-part")).toHaveText([
      `${needing}${read && `, ${read}`}`,
      /^Working for\s\d+\smin$/,
    ]);
    /* The title adds up both sessions. */
    await expect(page).toHaveTitle(`(${count + 1}) ${title} - agent-board`);
    if (project.name === "phone")
      await expectBarState(page, count, "Claude is working");
    else
      await expect(head.locator(".state-label .line-part")).toHaveText([
        /^Claude is working for\s\d+\smin$/,
      ]);
  };
  await expectNumbers(3, 2);
  const unread = toRead(page).locator(".grouped-number");
  await expect(unread).toHaveText("2");

  const letSave = await holdSaves(page);
  const posted = page.waitForRequest(
    (request) => request.method() === "POST" && /\/user$/.test(request.url()),
  );
  const gotIt = async (item: string) => {
    const sheet = await openItem(page, item);
    await sheet.getByRole("button", { name: "Got it" }).click();
    await expect(sheet).toBeHidden();
  };
  await gotIt("overdue-run");
  expect((await posted).postDataJSON()).toEqual({ close: true });
  await expectNumbers(2, 1);
  await expect(unread).toHaveText("1");
  await letSave();
  await expectNumbers(2, 1);

  await gotIt("shelf-move");
  await expectNumbers(1, 0);
  await expect(toRead(page)).toHaveCount(0);

  const fetched = /\/items\/overdue-run$/;
  await page.route(fetched, (route) =>
    route.fulfill({ status: 500, json: { error: "out of order" } }),
  );
  await page.locator("#read-reports-toggle").click();
  const sheet = await openItem(page, "overdue-run");
  await expect(sheet).toContainText("The report could not be loaded.");

  await page.unroute(fetched);
  await sheet.getByRole("button", { name: "Try again" }).click();
  await expect(sheet.locator(".report-body")).toHaveText(
    "Every member with a late book got a letter.",
  );
});

const READ_TITLE = "The returns desk is open again";
const READ_TEXT = "The new shelf is up and the desk took its first books.";

/** The report is among the read reports, whose fold the caller has opened, and its whole text in the
    sheet. */
async function expectReadAgain(page: Page): Promise<void> {
  const row = page
    .locator("#items-read-reports [data-item]")
    .filter({ hasText: READ_TITLE });
  await expect(row.locator(".line-part")).toHaveText([
    /^read\s(\d\d:\d\d|\d{1,2}\s\w{3,4})$/,
  ]);
  await row.click();
  const sheet = openedSheet(page);
  await expect(sheet.locator(".report-body")).toHaveText(READ_TEXT);
  await closeSheet(page);
}

for (const ended of [false, true])
  test(`a report stays within reach after Got it${ended ? " in a session that has ended" : ""}`, async ({
    page,
    sessions,
  }, { project }) => {
    const { sid } = await sessions.add({
      ended,
      items: { "returns-desk": report(READ_TITLE, READ_TEXT) },
    });
    await page.goto(`/#${sid}`);

    const sheet = await openItem(page, "returns-desk");
    await sheet.getByRole("button", { name: "Got it" }).click();
    await expect(sheet).toBeHidden();
    await page.locator("#read-reports-toggle").click();
    await expectReadAgain(page);

    /* A desk has the Control view beside the Overview until it is closed. */
    if (project.name !== "phone" && !ended) {
      await page.locator("#terminal-close").click();
      await expect(page.locator('.wrap[data-rails~="control"]')).toBeVisible();
      await expectReadAgain(page);
    }
  });

/** Holds every request for the text of the report but the first `passed`, and counts them all. */
async function holdTexts(
  page: Page,
  item: string,
  { passed }: { passed: number },
): Promise<{ asked: () => number; release: () => void }> {
  let asked = 0;
  let release!: () => void;
  const released = new Promise<void>((resolve) => (release = resolve));
  await page.route(new RegExp(`/items/${item}$`), async (route) => {
    asked += 1;
    if (asked > passed) await released;
    await route.continue();
  });
  return { asked: () => asked, release };
}

/** Presses Got it, whose save the caller holds, and opens the report again among the read ones. */
async function readAndOpenAgain(page: Page, item: string): Promise<Locator> {
  const sheet = await openItem(page, item);
  await sheet.getByRole("button", { name: "Got it" }).click();
  await expect(sheet).toBeHidden();
  await page.locator("#read-reports-toggle").click();
  await openItem(page, item);
  await expect(sheet.locator(".report-body")).toHaveText(READ_TEXT);
  return sheet;
}

test("a report opened again before its Got it is saved keeps its text once it is", async ({
  page,
  sessions,
}) => {
  const { sid } = await sessions.add({
    items: { "returns-desk": report(READ_TITLE, READ_TEXT) },
  });
  const texts = await holdTexts(page, "returns-desk", { passed: 1 });
  await page.goto(`/#${sid}`);
  const letSave = await holdSaves(page);
  const sheet = await readAndOpenAgain(page, "returns-desk");
  const text = sheet.locator(".report-body");
  expect(texts.asked()).toBe(1);

  /* The saved change gives the report a new version, whose text the open sheet asks for. */
  await letSave();
  await expect.poll(texts.asked).toBe(2);
  await expect(text).toHaveText(READ_TEXT);
  const answered = page.waitForResponse(/\/items\/returns-desk$/);
  texts.release();
  await answered;
  await expect(text).toHaveText(READ_TEXT);
  await expect(sheet.getByRole("status")).toHaveCount(0);
  expect(texts.asked()).toBe(2);
});

test("a report whose Got it is refused after it was read elsewhere keeps its text, also while a press holds the redraw back", async ({
  page,
  board,
  sessions,
}) => {
  const { sid } = await sessions.add({
    items: { "returns-desk": report(READ_TITLE, READ_TEXT) },
  });
  const texts = await holdTexts(page, "returns-desk", { passed: 1 });
  let refuse!: () => void;
  const refused = new Promise<void>((resolve) => (refuse = resolve));
  await page.route(/\/items\/returns-desk\/user$/, async (route) => {
    await refused;
    await route.fulfill({ status: 500, json: { error: "out of order" } });
  });
  await page.clock.install();
  await page.goto(`/#${sid}`);
  const sheet = await readAndOpenAgain(page, "returns-desk");

  await sheet.getByRole("button", { name: "Close", exact: true }).hover();
  await page.mouse.down();
  await board.cli(
    "item",
    "--session",
    sid,
    "returns-desk",
    JSON.stringify({ status: "done" }),
  );
  const read = boardRead(page);
  await poll(page);
  await (await read).finished();
  expect(texts.asked()).toBe(1);

  refuse();
  await expect.poll(texts.asked).toBe(2);
  await expect(sheet.locator(".report-body")).toHaveText(READ_TEXT);
  texts.release();
});

test("a report that is read elsewhere while its sheet is open keeps its text, its scroll and the focus", async ({
  page,
  board,
  sessions,
}) => {
  const { sid } = await sessions.add({
    items: { renewals: report("Two reminders per member", EVERY_BLOCK) },
  });
  const texts = await holdTexts(page, "renewals", { passed: 0 });
  await page.clock.install();
  await page.goto(`/#${sid}`);
  const sheet = await openItem(page, "renewals");
  const content = sheet.locator(".pane-body");
  const code = sheet.locator(".report-text pre");
  await code.focus();
  await content.evaluate((element) =>
    element.scrollTo({ top: 300, behavior: "instant" }),
  );
  const { top } = await scrollOf(content);
  expect(top).toBeGreaterThan(0);

  const expectUnmoved = async () => {
    await expect(sheet.getByText("Letter batch 30")).toHaveCount(1);
    await expect(sheet.getByRole("status")).toHaveCount(0);
    await expect(code).toBeFocused();
    expect((await scrollOf(content)).top).toBeCloseTo(top, 0);
  };
  await board.cli(
    "item",
    "--session",
    sid,
    "renewals",
    JSON.stringify({ status: "done" }),
  );
  await poll(page);
  await expect(sheet.getByRole("button", { name: "Got it" })).toHaveCount(0);
  await expect.poll(texts.asked).toBe(1);
  await expectUnmoved();

  const answered = page.waitForResponse(/\/items\/renewals$/);
  texts.release();
  await answered;
  await expectUnmoved();
  expect(texts.asked()).toBe(1);
});

test("read reports make no count anywhere, and their closed fold says how many there are", async ({
  page,
  sessions,
}, { project }) => {
  const { sid, title } = await sessions.add({
    items: Object.fromEntries(
      Array.from({ length: 7 }, (_, index) => [
        `note-${index + 1}`,
        report(`Shelf note ${index + 1}`, "Nothing to add.", {
          status: "done",
        }),
      ]),
    ),
    turn: { state: "stopped", minutes: 5 },
  });
  await page.goto(`/#${sid}`);
  const toggle = page.locator("#read-reports-toggle");
  await expect(toggle).toHaveText("Read reports 7");
  await expect(page).toHaveTitle(`${title} - agent-board`);
  expect(await isAmber(toggle), "the fold's label").toBe(false);

  if (project.name === "phone") {
    await expect(page.locator("#bar-label")).toHaveText("Your turn");
    await expect(page.locator("#phone-bar .count")).toHaveCount(0);
    await expect(page.locator("#place-items .count")).toHaveCount(0);
    await backToList(page);
  }
  const tab = tabOf(page, sid);
  await expect(page.locator("#sessions-running").locator(tab)).toHaveCount(1);
  await expect(tab.locator(".grouped-mark")).toHaveClass(/\bidle\b/);
  await expect(tab.locator(".count")).toHaveCount(0);
  await expect(tab).not.toHaveAttribute("data-waiting");
  if (project.name === "phone") await tab.click();

  await toggle.click();
  /* The header names its rows, with no second label. */
  await expect(page.locator("#items-read-reports .grouped-label")).toHaveCount(
    1,
  );
});

test("the read reports stand with the last read first, five of them until the rest are asked for", async ({
  page,
  sessions,
}) => {
  const { sid } = await sessions.add();
  const readAt = (day: number) => new Date(2026, 2, day, 14, 0).toISOString();
  await page.clock.setFixedTime(new Date(2026, 2, 7, 18, 0));
  const replies = await BoardReplies.of(page);
  replies.change((reply) =>
    changeSession(reply, sid, {
      items: Array.from({ length: 7 }, (_, index) => ({
        id: `note-${index + 1}`,
        kind: "report",
        status: "done",
        title: `Shelf note ${index + 1}`,
        resolvedAt: readAt(index + 1),
      })),
    }),
  );
  await page.goto(`/#${sid}`);
  await page.locator("#read-reports-toggle").click();

  const rows = page.locator("#items-read-reports [data-item]");
  const titles = rows.locator(".grouped-title");
  const notes = (...numbers: number[]) =>
    numbers.map((number) => `Shelf note ${number}`);
  await expect(titles).toHaveText(notes(7, 6, 5, 4, 3));
  await expect(rows.first().locator(".line-part")).toHaveText(["read 14:00"]);
  await expect(rows.nth(1).locator(".line-part")).toHaveText(["read 6 Mar"]);
  await page.getByRole("button", { name: "Show 2 more" }).click();
  await expect(titles).toHaveText(notes(7, 6, 5, 4, 3, 2, 1));
});

test("a reply to a report is typed through polls and saved as the user's words", async ({
  page,
  board,
  sessions,
}, { project }) => {
  const { sid } = await sessions.add({
    items: {
      renewals: report(
        "Two reminders per member",
        "The nightly job ran two times.",
      ),
    },
  });
  await page.clock.install();
  await page.goto(`/#${sid}`);
  const row = rowOf(page, "renewals");
  const sheet = openedSheet(page);
  const field = sheet.getByRole("textbox", { name: "Your reply" });

  const nothingToDo = page.locator("#main-items .items-empty");
  await expect(nothingToDo).toHaveText(
    "Nothing needs you, but there is something to read below.",
  );
  await openItem(page, "renewals");
  await sheet.getByRole("button", { name: "Reply…" }).click();
  await expect(field).toBeFocused();
  /* Each of these is a key of the view where no field has the focus. */
  const words = "jk hi / l, send one apology";
  await page.keyboard.type(words);
  await expect(field).toHaveValue(words);
  expect(new URL(page.url()).hash).toBe(`#${sid}`);

  await board.cli(
    "item",
    "--session",
    sid,
    "renewals",
    JSON.stringify({ title: "Two letters per member" }),
  );
  const answered = page.waitForResponse(/\/api\/board(\?|$)/);
  await poll(page);
  await answered;
  await expect(field).toBeFocused();
  await expect(field).toHaveValue(words);
  if (project.name === "phone") await expectFingerSize(sheet, "Send reply");

  const posted = page.waitForRequest(
    (request) => request.method() === "POST" && /\/user$/.test(request.url()),
  );
  await sheet.getByRole("button", { name: "Send reply" }).click();
  expect((await posted).postDataJSON()).toEqual({ answer: words });
  await expect(sheet).toBeHidden();
  await expect(nothingToDo).toHaveText("Nothing needs you right now.");

  await page.locator("#read-reports-toggle").click();
  const replied = /^replied\s(\d\d:\d\d|\d{1,2}\s\w{3,4})$/;
  await expect(row.locator(".line-part")).toHaveText([
    replied,
    `“${words}”`,
    "Sending.",
  ]);
  await openItem(page, "renewals");
  await expect(sheet).toContainText(`Your reply: ${words}`);
  await expect(sheet).toContainText("Saved. Sending.");
  await expect(sheet.getByRole("button", { name: "Got it" })).toHaveCount(0);
  await expect(sheet.getByRole("button", { name: "Copy reply" })).toBeVisible();
  await closeSheet(page);

  await board.cli(
    "item",
    "--session",
    sid,
    "renewals",
    JSON.stringify({ status: "done" }),
  );
  await poll(page);
  await expect(row.locator(".line-part")).toHaveText([replied, `“${words}”`]);
});

test("the state and a count with reports to read among it are shown whole, in a wide font too", async ({
  page,
  sessions,
}, { project }) => {
  const reports = Object.fromEntries(
    Array.from({ length: 12 }, (_, index) => [
      `note-${index + 1}`,
      report(`Note ${index + 1}`, "Nothing to add."),
    ]),
  );
  const TITLE =
    "Moving the local history archive and its card index downstairs";
  const { sid } = await sessions.add({
    title: TITLE,
    items: { "loan-period": LOAN_PERIOD, ...reports },
    turn: { state: "stopped", minutes: 12 },
  });
  /* The narrowest the list at the side can be; a phone has no such list. */
  await page.addInitScript(() =>
    localStorage.setItem("agent-board.sessions", "184"),
  );
  await page.goto(`/#${sid}`);

  const head = page.locator("#session");
  /* A phone's header holds neither the name nor the state, which its bar says. */
  const expectHeaderWhole = async () => {
    if (project.name !== "phone") {
      const state = head.locator(".state-label");
      await expect(state.locator(".line-part")).toHaveText([
        "Waiting for you",
        /^for\s\d+\smin$/,
      ]);
      await expect(state).toBeInViewport({ ratio: 1 });
      for (const part of ["h1", ".state-label"])
        await expectWithin(head.locator(part), head);
    }
    await expectNoSidewaysScrolling(page);
  };
  const tab = tabOf(page, sid);
  const expectRowWhole = async () => {
    await expect(tab).toHaveAttribute(
      "title",
      new RegExp(
        `^${TITLE}\\n1 needs you, 12 to read, waiting for\\u00a0\\d+\\u00a0min$`,
      ),
    );
    await expect(tab).toHaveAccessibleName(
      new RegExp(
        `^${TITLE}\\s+1 needs you, 12 to read, waiting for\\s\\d+\\smin\\s*13 in all: 1 needs you, 12 to read$`,
      ),
    );
    const [title, line, count] = [
      ".grouped-title",
      ".grouped-line",
      ".count",
    ].map((part) => tab.locator(part));
    const parts = line.locator(".line-part");
    await expect(parts).toHaveText([
      "1 needs you, 12 to read",
      /^waiting for\s\d+\smin$/,
    ]);
    await expect(count).toHaveText("13");
    for (const part of [title, line, count]) await expectWithin(part, tab);
    for (const part of await parts.all()) await expectWithin(part, line);
    expect((await rectangleOf(line)).top).toBeGreaterThanOrEqual(
      (await rectangleOf(title)).bottom - 1,
    );
    for (const part of [line, count]) {
      const { width, visibleWidth } = await scrollOf(part);
      expect(width).toBeLessThanOrEqual(visibleWidth);
    }
    await expectNoSidewaysScrolling(page);
  };
  const state = page.locator("#bar-state");

  for (const font of ["the page's own font", "a wide font"]) {
    if (font === "a wide font") await useWideFont(page);
    await expectHeaderWhole();
    if (project.name === "phone") {
      await expectBarState(page, 13, "Waiting for you");
      /* With no other session there is no "+N" chip to take the words' room. */
      await expect(page.locator("#sessions-back .count")).toHaveCount(0);
      await expectBarWordsInSight(page);
      await expect(page.locator("#place-items .count")).toHaveAttribute(
        "aria-label",
        "13 in all: 1 needs you, 12 to read",
      );
      await expectWithin(
        page.locator("#place-items .count"),
        page.locator("#places-bar"),
      );
      await expectWithin(state, page.locator("#phone-bar"));
      await backToList(page);
      await expectRowWhole();
      await tab.click();
    } else {
      const list = await rectangleOf(page.locator("#page-pane > .sessions"));
      expect(list.width).toBeCloseTo(184, 0);
      await expectRowWhole();
    }
  }

  if (project.name === "phone") {
    /* In Control the number stands on the way to the items. */
    await openPlace(page, "control");
    await expect(head).toBeHidden();
    await expect(page.locator("#place-items .count")).toHaveText("13");
  } else {
    /* With the Control view closed the Overview is wide, so the header has room to be one line. */
    await page.locator("#terminal-close").click();
    await expectHeaderWhole();
  }
});
