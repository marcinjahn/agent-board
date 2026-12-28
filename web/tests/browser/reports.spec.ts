import type { Locator, Page } from "@playwright/test";

import { backToList, openPlace } from "./navigation";
import { holdSaves, listsScroller, poll, rowOf, scrollRowTo } from "./overview";
import { placesInLine, rectangleOf, scrollOf } from "./support/geometry";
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

The job's page is [the run log](${LOG}).`;

const forYou = (page: Page) => page.getByRole("region", { name: "For you" });
const tabOf = (page: Page, sid: string) => page.locator(`[id="tab-${sid}"]`);

async function expectNoSidewaysScrolling(page: Page): Promise<void> {
  for (const scroller of ["html", "#page-pane", "#main-scroll"]) {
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
  row: Locator,
  ...buttons: string[]
): Promise<void> {
  for (const name of buttons) {
    const { height } = await rectangleOf(row.getByRole("button", { name }));
    expect(height, `the height of ${name}`).toBeGreaterThanOrEqual(44);
  }
}

test("an unread report shows its first lines, and all of its blocks where it stands", async ({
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
        Array.from({ length: 6 }, (_, index) => [
          `later-${index + 1}`,
          report(`Later note ${index + 1}`, "Nothing to add.", { order: 2 }),
        ]),
      ),
    },
    initiative: {
      name: "catalogue-migration",
      phases: [{ title: "Card index", status: "in_progress" }],
    },
  });
  const requested: string[] = [];
  page.on("request", (request) => requested.push(request.url()));
  await page.goto(`/#${sid}`);
  const row = rowOf(page, "renewals");
  const text = row.locator(".report-text");
  const code = text.locator("pre");
  const table = text.getByRole("region", { name: "Table" });
  const all = row.getByRole("button", { name: "Show all" });

  await expect(forYou(page).locator('[data-item="renewals"]')).toBeVisible();
  await expect(row.locator(".warning-mark")).toHaveText("Warning");
  const tops = [];
  for (const part of [rowOf(page, "loan-period"), forYou(page)])
    tops.push((await rectangleOf(part)).top);
  expect(tops).toEqual([...tops].sort((one, other) => one - other));
  await expect(
    page.locator('#main-items [data-view="initiative"]'),
  ).toHaveCount(0);

  await expect(all).toHaveAttribute("aria-expanded", "false");
  const lineHeight = await text.evaluate((element) =>
    parseFloat(getComputedStyle(element).lineHeight),
  );
  const cut = await rectangleOf(text);
  expect(cut.height).toBeCloseTo(6 * lineHeight, 0);
  expect((await rectangleOf(code)).top).toBeGreaterThanOrEqual(cut.bottom);
  await expectNoSidewaysScrolling(page);
  if (project.name === "phone")
    await expectFingerSize(row, "Got it", "Reply…", "Show all");

  await scrollRowTo(listsScroller(page, project.name), row, 120);
  const { top } = await rectangleOf(row);
  await all.click();

  const less = row.getByRole("button", { name: "Show less" });
  await expect(less).toHaveAttribute("aria-expanded", "true");
  expect((await rectangleOf(row)).top).toBeCloseTo(top, 0);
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
  await expectNoSidewaysScrolling(page);

  await expect(text).toContainText(SCRIPT);
  await expect(text).toContainText('<img src="tag-from-report.png">');
  await expect(text).toContainText("![cover](picture-from-report.png)");
  await expect(text).toContainText(SCRIPT_LINK);
  await expect(text.locator("script, img, iframe")).toHaveCount(0);
  await expect(text.getByRole("link")).toHaveCount(1);
  await expect(text.getByRole("link")).toHaveAttribute("href", LOG);
  await expect(text.locator(".address")).toHaveText(`(${LOG})`);
  expect(requested.filter((url) => url.includes("from-report"))).toEqual([]);

  await less.click();
  await expect(all).toHaveAttribute("aria-expanded", "false");
  expect((await rectangleOf(text)).height).toBeCloseTo(cut.height, 0);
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

test("reports to read count with what waits, and a read one is a finished item whose text is fetched when it is opened", async ({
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
  await expect(other.locator(".grouped-line-words")).toHaveText("1 to read");
  await expect(other.locator(".count-mark")).toHaveAttribute(
    "title",
    "To read",
  );
  await expect(other.locator(".count-mark")).toHaveAttribute(
    "aria-label",
    "1 to read",
  );
  await expect(other.locator(".grouped-mark")).toHaveClass(/\bidle\b/);
  await expect(page.locator("#sessions-running").locator(other)).toHaveCount(1);
  await expect(other).not.toHaveAttribute("data-waiting");
  if (project.name === "phone") {
    await expect(page.locator("#sessions-back .count")).toHaveCount(0);
    await page.goto(`/#${onlyReports}`);
    await expectBarState(page, 1, "Your turn");
    await expectBarWordsInSight(page);
    await page.goto(`/#${sid}`);
  } else {
    await page.goto(`/#${onlyReports}`);
    await expect(head.locator(".state")).toHaveText("Your turn");
    await page.goto(`/#${sid}`);
  }

  const amber = listed.locator(".count");
  await expect(amber).toHaveAttribute("title", "Needs you · 2 to read");
  await expect(amber).toHaveAttribute(
    "aria-label",
    "3 in all: 1 needs you, 2 to read",
  );
  const expectNumbers = async (count: number, toRead: number) => {
    const read = toRead ? `${toRead} to read` : "";
    const needing = `${count - toRead} ${count - toRead === 1 ? "needs" : "need"} you`;
    await expect(listed.locator(".count")).toHaveText(String(count));
    await expect(listed.locator(".grouped-line-words")).toHaveText(
      `${needing}${read && `, ${read}`}`,
    );
    await expect(listed.locator(".grouped-line-last")).toHaveText(
      "· Claude is working",
    );
    await expect(head.locator(".needs-band .count")).toHaveText(String(count));
    await expect(head.locator(".needs-words")).toContainText("Needs you");
    const line = head.locator(".state-line");
    if (!read) await expect(line).not.toContainText("to read");
    else {
      /* The number's name says its parts in a header of any width. */
      await expect(head.locator(".needs-band .count")).toHaveAttribute(
        "aria-label",
        `${count} in all: ${needing}, ${toRead} to read`,
      );
      /* A phone's header names the reports after the time; the desk's, of one line in this
         window, leaves them to the number. */
      if (project.name === "phone")
        await expect(line).toContainText(read, { useInnerText: true });
      else
        await expect(line).not.toContainText("to read", { useInnerText: true });
    }
    await expect(head.locator(".state")).toHaveText("Claude is working");
    /* The title adds up both sessions. */
    await expect(page).toHaveTitle(`(${count + 1}) ${title} - agent-board`);
    if (project.name === "phone")
      await expectBarState(page, count, "Claude is working");
  };
  await expectNumbers(3, 2);
  const unread = forYou(page).locator(".view-title > .number");
  await expect(unread).toHaveText("2");

  const letSave = await holdSaves(page);
  const posted = page.waitForRequest(
    (request) => request.method() === "POST" && /\/user$/.test(request.url()),
  );
  const row = rowOf(page, "overdue-run");
  await row.getByRole("button", { name: "Got it" }).click();
  expect((await posted).postDataJSON()).toEqual({ close: true });
  await expectNumbers(2, 1);
  await expect(unread).toHaveText("1");
  await letSave();
  await expectNumbers(2, 1);

  await rowOf(page, "shelf-move")
    .getByRole("button", { name: "Got it" })
    .click();
  await expectNumbers(1, 0);
  await expect(forYou(page)).toHaveCount(0);

  const fetched = /\/items\/overdue-run$/;
  await page.route(fetched, (route) =>
    route.fulfill({ status: 500, json: { error: "out of order" } }),
  );
  await page.locator("#done-toggle").click();
  const fold = row.getByRole("button", {
    name: "Details of The overdue run is through",
  });
  await expect(fold).toHaveAttribute("aria-expanded", "false");
  await fold.click();
  await expect(row).toContainText("The report could not be loaded.");

  await page.unroute(fetched);
  await row.getByRole("button", { name: "Try again" }).click();
  await expect(row.locator(".report-body")).toHaveText(
    "Every member with a late book got a letter.",
  );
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
  const field = row.getByRole("textbox", { name: "Your reply" });

  const nothingToDo = page.locator("#main-items").getByText(/needs you/);
  await expect(nothingToDo).toHaveText(
    "No decision or action needs you, but there is something to read under “For you”.",
  );
  await row.getByRole("button", { name: "Reply…" }).click();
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
  if (project.name === "phone") await expectFingerSize(row, "Send reply");

  const posted = page.waitForRequest(
    (request) => request.method() === "POST" && /\/user$/.test(request.url()),
  );
  await row.getByRole("button", { name: "Send reply" }).click();
  expect((await posted).postDataJSON()).toEqual({ answer: words });
  await expect(row).toContainText(`Your reply: ${words}`);
  await expect(row).toContainText("Saved. Sending.");
  await expect(row.getByRole("button", { name: "Got it" })).toHaveCount(0);
  await expect(row.getByRole("button", { name: "Copy reply" })).toBeVisible();
  await expect(nothingToDo).toHaveText("Nothing needs you right now.");
});

/** The band cuts nothing of its words, which may take more than one line. */
async function expectWholeWords(band: Locator): Promise<void> {
  await expectWithin(band.locator(".needs-words"), band);
  const { width, visibleWidth } = await scrollOf(band);
  expect(width).toBeLessThanOrEqual(visibleWidth);
}

test("a count with reports to read among it is shown whole, in a wide font too", async ({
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
  const expectHeaderWhole = async () => {
    const band = head.locator(".needs-band");
    await expect(band).toHaveText("13 Waiting for you · 12 to read");
    await expect(band).toBeInViewport({ ratio: 1 });
    for (const part of ["h1", ".needs-band"])
      await expectWithin(head.locator(part), head);
    await expectWholeWords(band);
    await expectNoSidewaysScrolling(page);
  };
  const tab = tabOf(page, sid);
  const expectRowWhole = async () => {
    /* What is cut of the row's words is whole in its tooltip and its accessible name. */
    await expect(tab).toHaveAttribute(
      "title",
      `${TITLE}\n1 needs you, 12 to read · 12 min ago`,
    );
    await expect(tab).toHaveAccessibleName(
      new RegExp(
        `^${TITLE} 1 needs you, 12 to read\\s*·\\s*12 min ago\\s*13 in all: 1 needs you, 12 to read$`,
      ),
    );
    const [title, line, time, count] = [
      ".grouped-title",
      ".grouped-line",
      ".grouped-line-next",
      ".count",
    ].map((part) => tab.locator(part));
    /* The row's words are cut where they are too long; the number and the time never are. */
    const words = line.locator(".grouped-line-words");
    await expect(words).toHaveText("1 needs you, 12 to read");
    await expect(time).toHaveText("· 12 min ago");
    await expect(count).toHaveText("13");
    for (const part of [title, line, count]) await expectWithin(part, tab);
    const [wordsPlace, timePlace] = await placesInLine(line, [words, time]);
    expect(wordsPlace).toBe("on the line");
    const said = await scrollOf(words);
    /* The list at its narrowest has no room for the words alone. */
    if (project.name !== "phone")
      expect(said.width).toBeGreaterThan(said.visibleWidth);
    if (said.width > said.visibleWidth) expect(timePlace).toBe("dropped");
    expect((await rectangleOf(line)).top).toBeGreaterThanOrEqual(
      (await rectangleOf(title)).bottom - 1,
    );
    for (const part of [time, count]) {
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
