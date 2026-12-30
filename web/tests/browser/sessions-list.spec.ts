import type { Locator, Page } from "@playwright/test";

import { BoardReplies, changeSession } from "./board-replies";
import { backToList } from "./navigation";
import { poll } from "./overview";
import { rectangleOf, scrollOf } from "./support/geometry";
import { expect, test } from "./support/test";
import { useWideFont } from "./support/wide-font";
import { addTaggedSessions, colourOf, edgeOf } from "./tagged-sessions";
import type { Tag } from "./tagged-sessions";

const STARTING = "opening-hours-1";

const question = { kind: "decision", title: "How long is a loan?" };

const working = { state: "working", minutes: 1 } as const;
const stopped = { state: "stopped", minutes: 2 } as const;

/* The stop is itself one thing that waits for the user. */
const STOPPED_ON_ERROR = [
  "1 needs you",
  "Stopped on an error",
  /^stopped (just\snow|\d+\smin\sago)$/,
];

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

/** Loads the page anew with a list of `width` px, on a desk. */
async function setListWidth(page: Page, width: number): Promise<void> {
  await page.evaluate(
    (stored) => localStorage.setItem("agent-board.sessions", stored),
    String(width),
  );
  await page.reload();
  const list = page.locator("#page-pane > .sessions");
  await expect
    .poll(async () => Math.round((await rectangleOf(list)).width))
    .toBe(width);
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
        { sid: counted.sid, tone: "idle", parts: ["1 needs you"] },
        {
          sid: blocked.sid,
          tone: "idle",
          parts: ["1 needs you", /^Blocked in the terminal/],
        },
        {
          sid: failed.sid,
          tone: "idle",
          parts: STOPPED_ON_ERROR,
        },
        {
          sid: damaged.sid,
          tone: "needs",
          parts: ["This board could not be read"],
        },
      ],
    },
    {
      id: "sessions-running",
      label: "Running",
      rows: [
        {
          sid: busy.sid,
          tone: "accent",
          parts: [/^Working for\s\d+\smin$/],
        },
        { sid: `starting:${STARTING}`, tone: "accent", parts: ["Starting"] },
        {
          sid: finished.sid,
          tone: "good",
          parts: ["Finished", /^finished \d+\smin\sago$/],
        },
        {
          sid: yourTurn.sid,
          tone: "idle",
          parts: [/^Your turn for\s\d+\smin$/],
        },
        {
          sid: idle.sid,
          tone: "idle",
          parts: ["Idle", /^last active (just\snow|\d+\smin\sago)$/],
        },
      ],
    },
  ];
  for (const { id, label, rows } of groups) {
    const group = page.locator("#" + id);
    await expect(page.locator(`#${id}-label`)).toHaveText(label);
    await expect(group.locator(".grouped-number")).toHaveText(
      String(rows.length),
    );
    for (const { sid, tone, parts } of rows) {
      const row = group.locator(`[id="tab-${sid}"]`);
      await expect(row.locator(".line-part")).toHaveText(parts);
      await expect(row.locator(".grouped-mark")).toHaveClass(
        new RegExp(`\\b${tone}\\b`),
      );
    }
  }
  await expect(rowOfSession(page, counted.sid).locator(".count")).toHaveText(
    "1",
  );
  /* The count is all that is amber on a counted row, and the row still says what waits. */
  for (const { sid } of [counted, blocked]) {
    const row = rowOfSession(page, sid);
    await expect(row.locator(".needs:not(.count)")).toHaveCount(0);
    await expect(row).toHaveAccessibleName(/\b1 needs you\b/);
  }

  const fold = page.locator("#ended-toggle");
  const over = rowOfSession(page, ended.sid);
  await expect(page.locator("#sessions-ended .grouped-number")).toHaveText("1");
  await expect(fold).toHaveAttribute("aria-expanded", "false");
  await expect(over).toHaveCount(0);
  await fold.click();
  await expect(fold).toHaveAttribute("aria-expanded", "true");
  await expect(over.locator(".line-part")).toHaveText([
    "Ended",
    /^last active (just\snow|\d+\smin\sago)$/,
  ]);
  await expect(over.locator(".grouped-mark")).toHaveClass(/\bfaint\b/);
  await fold.click();
  await expect(over).toHaveCount(0);

  /* Long enough without a word from a session that is working. */
  await page.clock.fastForward("31:00");
  await expect(rowOfSession(page, busy.sid).locator(".line-part")).toHaveText([
    /^No word for\s3\d\smin$/,
  ]);
});

test("a stop on an error says its kind in the row and the header, and the longest of them is in sight in a wide font", async ({
  page,
  board,
  sessions,
  isMobile,
}) => {
  const clause = "the organisation does not allow this sign-in";
  const [plain, refused] = await sessions.addAll([
    { turn: working },
    {
      title: "Sort the returned books by shelf and by room",
      items: { "loan-period": question },
      turn: working,
    },
  ]);
  for (const [sid, errorKind] of [
    [plain.sid, undefined],
    [refused.sid, "oauth_org_not_allowed"],
  ] as const)
    await board.request(`api/sessions/${sid}/events`, {
      name: sid,
      event: "StopFailure",
      at: new Date().toISOString(),
      errorKind,
    });
  await openList(page, plain.sid, isMobile);
  if (isMobile) await page.setViewportSize({ width: 375, height: 667 });
  else await setListWidth(page, 184);
  await useWideFont(page);

  const row = rowOfSession(page, refused.sid);
  await expect(rowOfSession(page, plain.sid).locator(".line-part")).toHaveText(
    STOPPED_ON_ERROR,
  );
  await expect(row.locator(".count")).toHaveText("2");
  await expect(
    row.locator(".line-part").filter({ hasText: "Stopped on an error" }),
  ).toHaveText(`Stopped on an error: ${clause}`);
  for (const { sid } of [plain, refused])
    await expectWholeParts(
      rowOfSession(page, sid).locator(".line-parts"),
      `${sid}, in a wide font`,
    );
  const box = await rectangleOf(row);
  const title = await rectangleOf(row.locator(".grouped-title"));
  expect(title.left).toBeGreaterThanOrEqual(box.left);
  expect(title.right).toBeLessThanOrEqual(box.right);

  await row.click();
  /* A phone's bar says the state in place of the header, in its short words. */
  if (isMobile) {
    const bar = page.locator("#bar-label");
    await expect(bar).toHaveText(`Stopped on an error: ${clause}`);
    expect((await rectangleOf(bar)).right).toBeLessThanOrEqual(375);
    return;
  }
  const head = page.locator("#session");
  const label = head.locator(".state-label");
  await expect(label.locator(".visually-hidden")).toContainText(
    `Your turn: the last turn stopped on an error: ${clause}`,
  );
  const headBox = await rectangleOf(head);
  for (const part of await label.locator(".line-part").all())
    expect((await rectangleOf(part)).right).toBeLessThanOrEqual(
      headBox.right + 0.5,
    );
  const { width, visibleWidth } = await scrollOf(head);
  expect(width).toBeLessThanOrEqual(visibleWidth);
});

test("the title of a counted row begins where that of a row without a count does", async ({
  page,
  board,
  sessions,
  isMobile,
}) => {
  const [counted, damaged] = await sessions.addAll([
    { items: { "loan-period": question } },
    {},
  ]);
  board.addDamagedSession(damaged.sid);
  await openList(page, counted.sid, isMobile);
  const row = rowOfSession(page, counted.sid);
  const other = rowOfSession(page, damaged.sid);
  await expect(row.locator(".grouped-mark")).toHaveClass(/\bidle\b/);
  await expect(other.locator(".grouped-mark")).toHaveClass(/\bneeds\b/);

  const expectAligned = async (where: string) =>
    expect(
      (await rectangleOf(row.locator(".grouped-title"))).left,
      `the start of the title, ${where}`,
    ).toBeCloseTo((await rectangleOf(other.locator(".grouped-title"))).left, 1);
  await expectAligned("in the page's own font");
  if (isMobile) await page.setViewportSize({ width: 375, height: 667 });
  await useWideFont(page);
  await expectAligned("in a wide font");
});

test("a count that comes on a poll changes the mark and leaves the row where it was", async ({
  page,
  board,
  sessions,
  isMobile,
}) => {
  const [open, blocked] = await sessions.addAll([{}, { turn: working }]);
  await board.request(`api/sessions/${blocked.sid}/events`, {
    name: blocked.sid,
    event: "PermissionRequest",
    at: new Date().toISOString(),
    tool: "Bash",
    description: "Count the returned books",
    callId: "call-1",
  });
  const replies = await BoardReplies.of(page);
  /* Waiting by its state alone, until the dialog that counts is read. */
  replies.change((reply) =>
    changeSession(reply, blocked.sid, { mirroredItems: [] }),
  );
  await page.clock.install();
  await openList(page, open.sid, isMobile);
  const row = rowOfSession(page, blocked.sid);
  const mark = row.locator(".grouped-mark");
  await expect(mark).toHaveClass(/\bneeds\b/);
  /* The row is as high as its words, which the count changes, and the mark is in its middle. */
  const placed = async () => {
    const { left, top, width } = await rectangleOf(row);
    const title = await rectangleOf(row.locator(".grouped-title"));
    const drawn = await rectangleOf(mark);
    return {
      row: { left, top, width },
      mark: { left: drawn.left, width: drawn.width, height: drawn.height },
      title: { left: title.left, top: title.top },
    };
  };
  const before = await placed();

  replies.change(() => {});
  await poll(page);
  await expect(row.locator(".count")).toHaveText("1");
  await expect(mark).toHaveClass(/\bidle\b/);
  expect(await placed()).toEqual(before);
});

/** Expects all the parts under a row's title in sight to their last words, with every separator
 * between two parts that stand side by side, and each time in one piece. */
async function expectWholeParts(line: Locator, message: string): Promise<void> {
  const { row, box, lineHeight, gap, cutsSideways, parts } =
    await line.evaluate((element) => {
      const style = getComputedStyle(element);
      const boxOf = (measured: Element | Range) => {
        const { left, top, right, bottom, width, height } =
          measured.getBoundingClientRect();
        return { left, top, right, bottom, width, height };
      };
      return {
        row: boxOf(element.closest(".tab")!),
        box: boxOf(element),
        lineHeight: parseFloat(style.lineHeight),
        gap: parseFloat(style.columnGap),
        cutsSideways: style.overflowX === "clip",
        parts: [...element.querySelectorAll(".line-part")].map((part) => {
          const words = document.createRange();
          words.selectNodeContents(part);
          const text = part.textContent!;
          /* Lines that are cut off are among these too. */
          const lastLine = [...words.getClientRects()].at(-1)!;
          const lastWords = (lastLine.top + lastLine.bottom) / 2;
          /* The words of a time are joined by no-break spaces. */
          const tops = new Set<number>();
          const texts = document.createTreeWalker(part, NodeFilter.SHOW_TEXT);
          while (texts.nextNode()) {
            const node = texts.currentNode as Text;
            const time = /[^ ]*\u00a0[^ ]*/.exec(node.data);
            if (!time) continue;
            words.setStart(node, time.index);
            words.setEnd(node, time.index + time[0].length);
            for (const { top } of words.getClientRects())
              tops.add(Math.round(top));
          }
          return { text, ...boxOf(part), lastWords, timeLines: tops.size };
        }),
      };
    });
  const tolerance = 0.5;
  const about = `${message}: ${JSON.stringify({ row, box, parts })}`;
  expect(cutsSideways, about).toBe(true);
  expect(parts.length, about).toBeGreaterThan(0);
  expect(box.bottom, about).toBeLessThanOrEqual(row.bottom + tolerance);

  for (const [index, part] of parts.entries()) {
    const which = `"${part.text}", ${about}`;
    const before = parts[index - 1];
    const beginsLine = !before || part.top > before.top + tolerance;
    /* The separator stands in the gap on the left of its part, so that of a part which begins a
       line is outside the box and cut off. */
    const from = beginsLine ? box.left : before.right + gap;
    expect(Math.abs(part.left - from), which).toBeLessThanOrEqual(tolerance);
    expect(part.right, which).toBeLessThanOrEqual(box.right + tolerance);
    expect(part.bottom, which).toBeLessThanOrEqual(box.bottom + tolerance);
    expect(part.lastWords, which).toBeLessThan(part.bottom);
    /* Only a part that fills its line may go on in the next one. */
    if (part.width < box.width - tolerance)
      expect(part.height, which).toBeLessThanOrEqual(lineHeight + tolerance);
    if (part.text.includes("\u00a0")) expect(part.timeLines, which).toBe(1);
  }
}

test("a row's parts are all in sight, a time never breaks, and its tooltip has all of them", async ({
  page,
  board,
  sessions,
  isMobile,
}) => {
  const items = { "loan-period": question };
  const initiative = {
    name: "catalogue-migration",
    phases: [
      { title: "Member records", status: "completed" },
      { title: "Loan records", status: "in_progress" },
    ],
  };
  const [counted, failed, blocked, busy, countedBusy, toRead, ...planning] =
    await sessions.addAll([
      { items, turn: stopped },
      { turn: working },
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
      { initiative, turn: working },
      { items, initiative, turn: working },
    ]);
  await board.request(`api/sessions/${failed.sid}/events`, {
    name: failed.sid,
    event: "StopFailure",
    at: new Date().toISOString(),
  });
  await board.request(`api/sessions/${blocked.sid}/events`, {
    name: blocked.sid,
    event: "PermissionRequest",
    at: new Date().toISOString(),
    tool: "Bash",
    description: "Count the returned books",
    callId: "call-1",
  });
  const [planned, countedPlanned] = planning;
  await openList(page, counted.sid, isMobile);

  const waits = /^waiting for\s\d+\smin$/;
  const works = /^Working for\s\d+\smin$/;
  const progress = ["Working", "1 of 2 phases", "1 in work"];
  const rows = [
    { session: counted, said: ["1 needs you", waits] },
    { session: failed, said: STOPPED_ON_ERROR },
    {
      session: blocked,
      said: ["1 needs you", /^Blocked in the terminal( for\s\d+\smin)?$/],
    },
    { session: busy, said: [works] },
    { session: countedBusy, said: ["1 needs you", works] },
    { session: toRead, said: ["1 needs you, 1 to read", waits] },
    { session: planned, said: progress },
    { session: countedPlanned, said: ["1 needs you", ...progress] },
  ];
  const expectRowsWhole = async (where: string) => {
    for (const { session, said } of rows) {
      const line = rowOfSession(page, session.sid).locator(".line-parts");
      await expect(line.locator(".line-part")).toHaveText(said);
      await expectWholeParts(line, `${session.title}, ${where}`);
    }
  };

  for (const { session, said } of rows) {
    const row = rowOfSession(page, session.sid);
    const parts = row.locator(".line-part");
    await expect(parts).toHaveText(said);
    const all = (await parts.allTextContents()).join(", ");
    await expect(row).toHaveAttribute("title", `${session.title}\n${all}`);
    await expect(row).toHaveAccessibleName(
      new RegExp(all.replace(/\s/g, "\\s")),
    );
  }

  if (!isMobile) {
    for (const width of [184, 236]) {
      await setListWidth(page, width);
      await expectRowsWhole(`a list of ${width} px`);
    }
    return;
  }

  await page.setViewportSize({ width: 320, height: 667 });
  await expectRowsWhole("a phone of 320 px");
  await page.setViewportSize({ width: 375, height: 667 });
  await expectRowsWhole("a phone of 375 px");
  await page.setViewportSize({ width: 844, height: 390 });
  await expectRowsWhole("a phone on its side");

  /* Here the list stands at the side, narrower than on a phone. */
  await page.setViewportSize({ width: 1133, height: 744 });
  await expect(page.locator("#session h1")).toBeVisible();
  await expectRowsWhole("a list at the side");
});

/** Expects the tag edge of a row in the colour of its tag, and no corner of its group to cut it. */
async function expectWholeEdge(row: Locator, tag: Tag): Promise<void> {
  const edge = await edgeOf(row);
  const about = `the edge of ${tag}: ${JSON.stringify(edge)}`;
  expect(edge.drawn, about).toBe(true);
  expect(edge.colour, about).toBe(await colourOf(row.page(), tag));
  expect(edge.width, about).toBe(3);
  const { height } = await rectangleOf(row);
  expect(edge.top + edge.height + edge.bottom, about).toBeCloseTo(height, 0);

  const corner = await row.evaluate((element) =>
    parseFloat(
      getComputedStyle(element.closest(".grouped-rows")!).borderTopLeftRadius,
    ),
  );
  /* The round end of the edge is a circle, whose farthest point from the middle of the group's own
     round corner has to be within that corner. */
  const round = Math.min(edge.radius, edge.width / 2);
  for (const inset of [edge.top, edge.bottom]) {
    const across = Math.max(0, corner - edge.left - round);
    const down = Math.max(0, corner - inset - round);
    if (across && down)
      expect(Math.hypot(across, down) + round, about).toBeLessThanOrEqual(
        corner,
      );
  }
}

test("a tag is an edge on its session's row that moves nothing, and is said in the tooltip and in the header", async ({
  page,
  board,
  sessions,
  isMobile,
}) => {
  const { sky, teal, untagged, lime, pink, purple, counted, ended } =
    await addTaggedSessions(board, sessions);
  await openList(page, untagged.sid, isMobile);

  const expectSameText = async (where: string) => {
    const [tagged, plain] = [teal, untagged].map(({ sid }) =>
      rowOfSession(page, sid),
    );
    /* Both say how long ago they were active, and the minute may turn between two readings. */
    await expect(async () => {
      expect(await tagged.locator(".line-part").allTextContents()).toEqual(
        await plain.locator(".line-part").allTextContents(),
      );
      const text = await rectangleOf(tagged.locator(".grouped-text"));
      const plainText = await rectangleOf(plain.locator(".grouped-text"));
      expect(text.left, `the text's start, ${where}`).toBeCloseTo(
        plainText.left,
        1,
      );
      expect(text.width, `the text's width, ${where}`).toBeCloseTo(
        plainText.width,
        1,
      );
      expect(
        (await rectangleOf(tagged)).height,
        `the row's height, ${where}`,
      ).toBeCloseTo((await rectangleOf(plain)).height, 1);
    }).toPass({ timeout: 5000 });
  };
  if (isMobile)
    for (const width of [375, 320]) {
      await page.setViewportSize({ width, height: 667 });
      await expectSameText(`a phone of ${width} px`);
    }
  else
    for (const width of [184, 236]) {
      await setListWidth(page, width);
      await expect(rowOfSession(page, teal.sid)).toBeVisible();
      await expectSameText(`a list of ${width} px`);
    }

  await page.locator("#ended-toggle").click();
  for (const [{ sid }, tag] of [
    [sky, "sky"],
    [teal, "teal"],
    [lime, "lime"],
    [pink, "pink"],
    [purple, "purple"],
    [counted, "pink"],
    [ended, "sky"],
  ] as const) {
    const row = rowOfSession(page, sid);
    await expect(row).toHaveAttribute("title", new RegExp(`, tagged ${tag}$`));
    await expect(row).toHaveAccessibleName(new RegExp(`tagged ${tag}`));
    await expectWholeEdge(row, tag);
  }
  const running = page.locator("#sessions-running .tab");
  await expect(running.first()).toHaveId(`tab-${sky.sid}`);
  await expect(running.last()).toHaveId(`tab-${purple.sid}`);

  const plain = rowOfSession(page, untagged.sid);
  await expect(plain).not.toHaveAttribute("title", /tagged/);
  expect((await edgeOf(plain)).drawn).toBe(false);

  if (isMobile) return;
  const tagInHeader = page.locator("#session h1 .session-tag");
  await expect(page.locator("#session h1")).toHaveText(untagged.title);
  await expect(tagInHeader).toHaveCount(0);
  await rowOfSession(page, teal.sid).click();
  await expect(tagInHeader).toHaveText("teal");
  await expect(tagInHeader).toHaveAccessibleName("tagged teal");
});

test("a long title is whole in the header beside the list, and has two lines in its row", async ({
  page,
  sessions,
  isMobile,
}) => {
  test.skip(isMobile, "a phone's header does not hold the title");
  await page.setViewportSize({ width: 1400, height: 900 });
  const { sid, title } = await sessions.add({
    title:
      "Move the local history archive and its card index downstairs, then " +
      "renumber every shelf of the reading room before the winter opening and " +
      "tell the volunteers",
  });
  await page.goto(`/#${sid}`);
  const header = page.locator("#session");
  const heading = header.locator("h1");
  await expect(heading).toHaveText(title);
  const cut = await heading.evaluate(
    (element) =>
      element.scrollWidth > element.clientWidth ||
      element.scrollHeight > element.clientHeight + 1,
  );
  expect(cut, "the title in the header is cut").toBe(false);
  expect((await rectangleOf(heading)).bottom).toBeLessThanOrEqual(
    (await rectangleOf(header)).bottom,
  );

  const listed = rowOfSession(page, sid).locator(".grouped-title");
  await expect(listed).toHaveText(title);
  const lines = await listed.evaluate(
    (element) =>
      element.clientHeight / parseFloat(getComputedStyle(element).lineHeight),
  );
  expect(Math.round(lines), "lines of the title in its row").toBe(2);
});

const askedAt = () => new Date(Date.now() - 3 * 60_000).toISOString();

const pauseIn = (state: string, words: string, fields: object = {}) => ({
  pause: { state, forced: false, words, askedAt: askedAt(), ...fields },
});

const paused = () => pauseIn("paused", "Paused", { pausedAt: askedAt() });

test("paused sessions stand between the running and the ended, and one that waits says so with the bars", async ({
  page,
  sessions,
  isMobile,
}) => {
  const [busy, pausing, resting, resuming, failed, deciding] =
    await sessions.addAll([
      { turn: working },
      { title: "Count the atlases on the upper floor", turn: working },
      {},
      {},
      {},
      { items: { "loan-period": question } },
      { ended: true },
    ]);
  const refused =
    "Could not be resumed: the directory of the reading room is on a disk that is not there";
  const replies = await BoardReplies.of(page);
  await page.clock.install();
  await openList(page, busy.sid, isMobile);
  await expect(page.locator("#sessions-running")).toBeVisible();
  await expect(page.locator("#sessions-paused")).toHaveCount(0);

  replies.change((reply) => {
    changeSession(
      reply,
      pausing.sid,
      pauseIn("pausing", "Pausing… waits for the question in the terminal", {
        held: true,
        heldBy: "dialog",
      }),
    );
    changeSession(reply, resting.sid, paused());
    changeSession(reply, resuming.sid, pauseIn("resuming", "Resuming…"));
    changeSession(reply, failed.sid, {
      ...paused(),
      resumeFailed: { reason: "no directory", words: refused },
    });
    changeSession(reply, deciding.sid, paused());
  });
  await poll(page);

  const group = page.locator("#sessions-paused");
  await expect(page.locator("#sessions-paused-label")).toHaveText("Paused");
  await expect(group.locator(".grouped-number")).toHaveText("4");
  const tops: number[] = [];
  for (const id of ["waiting", "running", "paused", "ended"])
    tops.push((await rectangleOf(page.locator("#sessions-" + id))).top);
  expect(tops).toEqual(tops.toSorted((one, other) => one - other));

  for (const [{ sid }, words] of [
    [pausing, /^Pausing… waits for the question in the terminal/],
    [resting, /^Paused/],
    [resuming, "Resuming…"],
    [failed, refused],
  ] as const) {
    const row = group.locator(`[id="tab-${sid}"]`);
    await expect(row.locator(".line-part").first()).toHaveText(words);
    await expect(row.locator(".grouped-signs")).toHaveCount(0);
  }

  const waits = page.locator(`#sessions-waiting [id="tab-${deciding.sid}"]`);
  const bars = waits.getByRole("img", { name: "paused", exact: true });
  await expect(bars).toBeVisible();
  await expect(waits).toHaveAccessibleName(/\bpaused\b/);
  const sign = await rectangleOf(bars);
  expect(sign.left).toBeGreaterThanOrEqual(
    (await rectangleOf(waits.locator(".grouped-title"))).right,
  );
  expect(sign.right).toBeLessThanOrEqual(
    (await rectangleOf(waits.locator(".count"))).left,
  );
  await expect(waits.locator(".line-part").nth(1)).toHaveText(/^Paused/);

  const expectWordsWhole = async (where: string) => {
    for (const { sid, title } of [pausing, resting, failed, deciding])
      await expectWholeParts(
        rowOfSession(page, sid).locator(".line-parts"),
        `${title}, ${where}`,
      );
  };
  if (isMobile) await page.setViewportSize({ width: 320, height: 667 });
  else await setListWidth(page, 184);
  await expect(group).toBeVisible();
  await expectWordsWhole("in the page's own font");
  await useWideFont(page);
  await expectWordsWhole("in a wide font");

  replies.change(() => {});
  await poll(page);
  await expect(group).toHaveCount(0);
});

test("a silenced session has a grey count and the crossed bell, and is counted beside the others", async ({
  page,
  sessions,
  isMobile,
}) => {
  const items = { "loan-period": question };
  const [open, calling, quiet] = await sessions.addAll([
    {},
    { items },
    { title: "Sort the returned books by shelf and by room", items },
  ]);
  const silenced = { silenced: { since: askedAt() } };
  const replies = await BoardReplies.of(page);
  replies.change((reply) => changeSession(reply, quiet.sid, silenced));
  await page.clock.install();
  await openList(page, open.sid, isMobile);

  const group = page.locator("#sessions-waiting");
  const row = rowOfSession(page, quiet.sid);
  const other = rowOfSession(page, calling.sid);
  await expect(group.locator(".grouped-number")).toHaveText("1");
  await expect(group.locator(".grouped-aside")).toHaveText("· 1 silenced");
  await expect(page).toHaveTitle(/^\(1\)/);

  const bell = row.getByRole("img", { name: "silenced", exact: true });
  await expect(bell).toBeVisible();
  await expect(row).toHaveAccessibleName(/\bsilenced\b/);
  await expect(row.locator(".count")).toHaveText("1");
  await expect(row.locator(".count")).toHaveClass(/\bquiet\b/);
  await expect(other.locator(".count")).not.toHaveClass(/\bquiet\b/);
  await expect(row.locator(".grouped-mark").first()).toHaveClass(/\bidle\b/);
  await expect(row.locator(".grouped-title")).toHaveCSS("font-weight", "400");
  await expect(other.locator(".grouped-title")).toHaveCSS("font-weight", "600");
  expect((await rectangleOf(bell)).left).toBeGreaterThanOrEqual(
    (await rectangleOf(row.locator(".grouped-title"))).right,
  );

  replies.change((reply) => {
    for (const { sid } of [calling, quiet]) changeSession(reply, sid, silenced);
  });
  await poll(page);
  await expect(group.locator(".grouped-number")).toHaveText("0");
  await expect(group.locator(".grouped-aside")).toHaveText("· 2 silenced");
  await expect(page).not.toHaveTitle(/^\(/);
});

test("in a narrow list the count of the silenced goes to the next line as one piece", async ({
  page,
  sessions,
  isMobile,
}) => {
  test.skip(isMobile, "only a desk's list can be made narrow");
  const items = { "loan-period": question };
  const [open, , quiet] = await sessions.addAll([{}, { items }, { items }]);
  const replies = await BoardReplies.of(page);
  replies.change((reply) =>
    changeSession(reply, quiet.sid, { silenced: { since: askedAt() } }),
  );
  await openList(page, open.sid, isMobile);
  const group = page.locator("#sessions-waiting");
  const linesOf = (part: Locator) =>
    part.evaluate((element) => {
      const range = document.createRange();
      range.selectNodeContents(element);
      return [
        ...new Set([...range.getClientRects()].map(({ top }) => top)),
      ].map(Math.round);
    });

  for (const width of [184, 240]) {
    await setListWidth(page, width);
    for (const font of ["the page's own font", "a wide font"]) {
      if (font === "a wide font") await useWideFont(page);
      const where = `${width} px, ${font}`;
      const label = await linesOf(page.locator("#sessions-waiting-label"));
      const number = await linesOf(group.locator(".grouped-number"));
      const aside = await linesOf(group.locator(".grouped-aside"));
      expect(label.length, where).toBeLessThanOrEqual(2);
      expect(number, where).toHaveLength(1);
      expect(aside, where).toHaveLength(1);
      expect(aside[0], where).toBeGreaterThanOrEqual(number[0]);
      const { width: whole, visibleWidth } = await scrollOf(
        group.locator(".grouped-label"),
      );
      expect(whole, where).toBeLessThanOrEqual(visibleWidth);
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
  const replies = await BoardReplies.of(page);
  await page.clock.install();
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

  /* A silenced session is still a row below the line, and calls nobody. */
  const last = await page
    .locator("#sessions-waiting .tab")
    .last()
    .getAttribute("id");
  replies.change((reply) =>
    changeSession(reply, last!.replace("tab-", ""), {
      silenced: { since: askedAt() },
    }),
  );
  await poll(page);
  await expect(line.locator(".count")).toHaveText(String(below - running - 1));
  await expect(line).toContainText(`${below} more below`);
});
