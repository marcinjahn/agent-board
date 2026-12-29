import type { Locator, Page } from "@playwright/test";

import { backToList } from "./navigation";
import { poll } from "./overview";
import { placesInLine, rectangleOf } from "./support/geometry";
import { expect, test } from "./support/test";

const STARTING = "opening-hours-1";

const question = { kind: "decision", title: "How long is a loan?" };

const working = { state: "working", minutes: 1 } as const;
const stopped = { state: "stopped", minutes: 2 } as const;

const rowOfSession = (page: Page, sid: string) =>
  page.locator(`[id="tab-${sid}"]`);

/** Opens the page on the session `sid`, with the sessions list in sight. */
async function openList(
  page: Page,
  sid: string,
  isMobile: boolean,
): Promise<void> {
  await page.goto(`/#${sid}`);
  if (isMobile) await backToList(page);
  await expect(page.locator("#tabs")).toBeVisible();
}

test("each session stands in the group of its state, with its mark and its words", async ({
  page,
  board,
  sessions,
  isMobile,
}) => {
  const [counted, blocked, failed, damaged, busy, finished, yourTurn, ...rest] =
    await sessions.addAll([
      { items: { "loan-period": question } },
      { turn: working },
      { turn: working },
      {},
      { turn: working },
      { turn: stopped },
      { turn: stopped },
      {},
      { ended: true },
    ]);
  const [idle, ended] = rest;
  const send = (sid: string, event: string, fields: object = {}) =>
    board.request(`api/sessions/${sid}/events`, {
      name: sid,
      event,
      at: new Date().toISOString(),
      ...fields,
    });
  await send(blocked.sid, "PermissionRequest", {
    tool: "Bash",
    description: "Count the returned books",
    callId: "call-1",
  });
  await send(failed.sid, "StopFailure");
  await board.cli("finished", "--session", finished.sid, "Returns sorted");
  await page.route(/\/api\/board(\?|$)/, async (route) => {
    const response = await route.fetch();
    const reply = await response.json();
    reply.starting = [{ name: STARTING, directory: "/srv/lending-library" }];
    await route.fulfill({ response, json: reply });
  });
  /* Its Claude Code goes on running while the board cannot be read. */
  board.addDamagedSession(damaged.sid);
  await page.clock.install();
  await openList(page, idle.sid, isMobile);

  const groups = [
    {
      id: "sessions-waiting",
      label: "Waiting for you",
      rows: [
        { sid: counted.sid, tone: "needs", words: "1 needs you" },
        {
          sid: blocked.sid,
          tone: "needs",
          words: "1 needs you",
          rest: /Blocked in the terminal$/,
        },
        { sid: failed.sid, tone: "needs", words: "Stopped on an error" },
        {
          sid: damaged.sid,
          tone: "needs",
          words: "This board could not be read",
        },
      ],
    },
    {
      id: "sessions-running",
      label: "Running",
      rows: [
        { sid: busy.sid, tone: "accent", words: "Claude is working" },
        { sid: `starting:${STARTING}`, tone: "accent", words: "Starting" },
        { sid: finished.sid, tone: "good", words: "Finished" },
        { sid: yourTurn.sid, tone: "idle", words: "Your turn" },
        { sid: idle.sid, tone: "idle", words: "Idle" },
      ],
    },
  ];
  for (const { id, label, rows } of groups) {
    const group = page.locator("#" + id);
    await expect(page.locator(`#${id}-label`)).toHaveText(label);
    await expect(group.locator(".grouped-number")).toHaveText(
      String(rows.length),
    );
    for (const { sid, tone, words, rest } of rows) {
      const row = group.locator(`[id="tab-${sid}"]`);
      await expect(row.locator(".grouped-line-words")).toHaveText(words);
      const after = row.locator(".grouped-line-last");
      if (rest) await expect(after).toHaveText(rest);
      else await expect(after).toHaveCount(0);
      await expect(row.locator(".grouped-mark")).toHaveClass(
        new RegExp(`\\b${tone}\\b`),
      );
    }
  }
  await expect(rowOfSession(page, counted.sid).locator(".count")).toHaveText(
    "1",
  );

  const fold = page.locator("#ended-toggle");
  const over = rowOfSession(page, ended.sid);
  await expect(page.locator("#sessions-ended .grouped-number")).toHaveText("1");
  await expect(fold).toHaveAttribute("aria-expanded", "false");
  await expect(over).toHaveCount(0);
  await fold.click();
  await expect(fold).toHaveAttribute("aria-expanded", "true");
  await expect(over.locator(".grouped-line-words")).toHaveText("Ended");
  await expect(over.locator(".grouped-mark")).toHaveClass(/\bfaint\b/);
  await fold.click();
  await expect(over).toHaveCount(0);

  /* Long enough without a word from a session that is working. */
  await page.clock.fastForward("31:00");
  await expect(
    rowOfSession(page, busy.sid).locator(".grouped-line-words"),
  ).toHaveText("Working, no word for 30 min");
});

/** Every word of `part` is in sight within `outer`; words that an element cuts count as they would
 * stand without the cut. */
async function expectWordsWithin(part: Locator, outer: Locator): Promise<void> {
  const words = await part.evaluate((element) => {
    const range = document.createRange();
    range.selectNodeContents(element);
    const { left, top, right, bottom, width } = range.getBoundingClientRect();
    return { left, top, right, bottom, width };
  });
  const room = await rectangleOf(outer);
  const message = `${await part.textContent()} at ${JSON.stringify(words)} in ${JSON.stringify(room)}`;
  expect(words.width, message).toBeGreaterThan(0);
  expect(words.left, message).toBeGreaterThanOrEqual(room.left - 1);
  expect(words.top, message).toBeGreaterThanOrEqual(room.top - 1);
  expect(words.right, message).toBeLessThanOrEqual(room.right + 1);
  expect(words.bottom, message).toBeLessThanOrEqual(room.bottom + 1);
}

/** Narrows the line px by px until the age in it just fits, and expects the age in one piece at every
 * width. In a line of half that width the age breaks, and all of it stays within the line. */
async function expectAgeInOnePiece(line: Locator): Promise<void> {
  const found = await line.evaluate((element) => {
    const age = element.querySelector("[data-ts]")!;
    const words = document.createRange();
    words.selectNodeContents(age);
    const own = Math.ceil(words.getBoundingClientRect().width);
    const full = Math.floor(element.getBoundingClientRect().width);
    const broken: number[] = [];
    for (let width = full; width >= own; width--) {
      element.style.width = `${width}px`;
      if (words.getClientRects().length !== 1) broken.push(width);
    }
    const last = words.getBoundingClientRect();
    const narrowest = element.getBoundingClientRect();
    element.style.width = `${Math.floor(own / 2)}px`;
    const wrapped = words.getBoundingClientRect();
    const tooNarrow = element.getBoundingClientRect();
    const tops = [...words.getClientRects()].map(({ top }) => Math.round(top));
    element.style.width = "";
    return {
      widths: full - own,
      broken,
      beyond: last.right - narrowest.right,
      below: last.top - narrowest.top,
      wrappedLines: new Set(tops).size,
      wrappedBeyond: Math.max(
        tooNarrow.left - wrapped.left,
        wrapped.right - tooNarrow.right,
        wrapped.bottom - tooNarrow.bottom,
      ),
    };
  });
  expect(found.widths, "how far the line is narrowed").toBeGreaterThan(0);
  expect(found.broken, "the widths at which the age breaks").toEqual([]);
  expect(found.beyond, "past the end of the line").toBeLessThanOrEqual(0.5);
  expect(found.below, "moved to a line below").toBeGreaterThan(10);
  expect(
    found.wrappedLines,
    "the lines of an age wider than its line",
  ).toBeGreaterThan(1);
  expect(
    found.wrappedBeyond,
    "past the edges of a line narrower than the age",
  ).toBeLessThanOrEqual(0.5);
}

test("a row's second line is made of whole parts, and its tooltip has all of it", async ({
  page,
  board,
  sessions,
  isMobile,
}) => {
  if (isMobile) await page.setViewportSize({ width: 375, height: 667 });
  const items = { "loan-period": question };
  const [counted, failed, busy, countedBusy, toRead] = await sessions.addAll([
    { items, turn: stopped },
    { turn: working },
    { turn: working },
    { items, turn: working },
    {
      items: {
        ...items,
        "shelf-count": {
          kind: "report",
          title: "The shelves are counted",
          body: "Nothing is missing.",
        },
      },
      turn: stopped,
    },
  ]);
  await board.request(`api/sessions/${failed.sid}/events`, {
    name: failed.sid,
    event: "StopFailure",
    at: new Date().toISOString(),
  });
  await openList(page, counted.sid, isMobile);

  const rows = [
    { session: counted, said: "1 needs you" },
    { session: failed, said: "Stopped on an error" },
    { session: busy, said: "Claude is working" },
    {
      session: countedBusy,
      said: "1 needs you",
      state: "Claude is working",
    },
    { session: toRead, said: "1 needs you, 1 to read" },
  ];
  const partsOf = (sid: string) => {
    const row = rowOfSession(page, sid);
    return {
      row,
      text: row.locator(".grouped-text"),
      line: row.locator(".grouped-line"),
      words: row.locator(".grouped-line-words"),
      time: row.locator(".grouped-line-next"),
      after: row.locator(".grouped-line-last"),
    };
  };
  for (const { session, said, state } of rows) {
    const { row, text, line, words, time, after } = partsOf(session.sid);

    await expect(words).toHaveText(said);
    if (state) await expect(after).toHaveText(`· ${state}`);
    else await expect(after).toHaveCount(0);
    await expect(time).toHaveText(/^\s*· (just now|\d+ min ago)$/);

    for (const part of state ? [words, time, after] : [words, time]) {
      await expectWordsWithin(part, line);
      await expectWordsWithin(part, text);
    }
    await expectWordsWithin(line, row);
    if (isMobile)
      expect(
        await placesInLine(line, [words, time]),
        `the words and the time of ${said}`,
      ).toEqual(["on the line", "on the line"]);

    const age = await time.textContent();
    const stateEnd = state ? ` · ${state}` : "";
    await expect(row).toHaveAttribute(
      "title",
      `${session.title}\n${said}${age}${stateEnd}`,
    );
    await expect(row).toHaveAccessibleName(
      new RegExp(
        [said, "(just now|\\d+ min ago)", state]
          .filter(Boolean)
          .join("\\s*·\\s*"),
      ),
    );
  }
  for (const { sid } of [counted, countedBusy])
    await expectAgeInOnePiece(partsOf(sid).line);

  if (isMobile) {
    await page.setViewportSize({ width: 844, height: 390 });
    const { line, words, time, after } = partsOf(countedBusy.sid);
    expect(await placesInLine(line, [words, time, after])).toEqual([
      "on the line",
      "on the line",
      "on the line",
    ]);

    /* Here the list stands at the side, narrower than on a phone. */
    await page.setViewportSize({ width: 1133, height: 744 });
    await expect(page.locator("#session h1")).toBeVisible();
    const narrow = partsOf(toRead.sid);
    await expect(narrow.words).toHaveText("1 needs you, 1 to read");
    for (const part of [narrow.words, narrow.time]) {
      await expectWordsWithin(part, narrow.line);
      await expectWordsWithin(part, narrow.text);
    }
  }
});

test("a row that moves to another group keeps the focus, and a group without rows is absent", async ({
  page,
  board,
  sessions,
  isMobile,
}) => {
  const [first, second] = await sessions.addAll([{}, {}]);
  await page.clock.install();
  await openList(page, first.sid, isMobile);
  const waiting = page.locator("#sessions-waiting");
  const row = rowOfSession(page, second.sid);
  await expect(page.locator("#sessions-running")).toBeVisible();
  await expect(waiting).toHaveCount(0);
  await expect(page.locator("#sessions-ended")).toHaveCount(0);
  await row.focus();

  await board.cli(
    "item",
    "--session",
    second.sid,
    "loan-period",
    JSON.stringify(question),
  );
  await poll(page);

  await expect(waiting.locator(`[id="tab-${second.sid}"]`)).toBeFocused();
});

test("the line under an overflowing list counts the rows below it, and those that wait", async ({
  page,
  sessions,
  isMobile,
}) => {
  test.skip(isMobile, "a phone's list scrolls with the page, with no line");
  await page.setViewportSize({ width: 1400, height: 400 });
  const running = 2;
  const added = await sessions.addAll([
    ...Array.from({ length: 12 }, () => ({
      items: { "loan-period": question },
    })),
    ...Array.from({ length: running }, () => ({})),
  ]);
  await openList(page, added[0].sid, isMobile);
  await expect(page.locator("#tabs .tab")).toHaveCount(added.length);
  const line = page.locator("#tabs-more");
  await expect(line).toBeVisible();
  await expect(line).toHaveAttribute("data-below", /^[1-9]\d*$/);
  const below = Number(await line.getAttribute("data-below"));

  /* The rows of the running sessions are the last, so all others below the line wait. */
  expect(below).toBeGreaterThan(running);
  await expect(line).toContainText(`${below} more below`);
  await expect(line.locator(".count")).toHaveText(String(below - running));
});
