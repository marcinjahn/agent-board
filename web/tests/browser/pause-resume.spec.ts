import type { Locator, Page } from "@playwright/test";

import { answerControls, BoardReplies, changeSession } from "./board-replies";
import { expectNoSidewaysScrolling } from "./initiative";
import {
  closeSessionMenu,
  menuButton,
  openSessionMenu,
  sessionMenu,
} from "./navigation";
import { rowOf } from "./overview";
import { standInForClipboard } from "./support/clipboard";
import { rectangleOf, scrollOf } from "./support/geometry";
import { expect, test } from "./support/test";
import { useWideFont } from "./support/wide-font";

const PRESS_ROUTE =
  /\/api\/sessions\/[^/]+\/(pause|resume|resumed-start|silenced)$/;

type Fields = Record<string, unknown>;
type Sent = { route: string; body: unknown };

/** Answers what the user presses, and gives what was sent. Until `answered` nothing is answered. */
async function pressesSent(
  page: Page,
  { status = 200, answered = Promise.resolve() } = {},
): Promise<Sent[]> {
  const sent: Sent[] = [];
  await page.route(PRESS_ROUTE, async (route) => {
    const request = route.request();
    sent.push({
      route: PRESS_ROUTE.exec(request.url())![1],
      body: request.postDataJSON(),
    });
    await answered;
    await route.fulfill({ status, json: {} });
  });
  return sent;
}

/** The entries of the menu under the choice of a tag. */
const entriesOf = (menu: Locator) =>
  menu.locator(".control-actions .btn:not(.tag-choice)");

/** A live session with a name can be joined from a terminal and given a window. */
const JOINS = ["Copy", "Open a window on the desktop"];

/** What a press left in the head, whose menu can say the same. */
const headReason = (page: Page) => page.locator("#session > .pause-reason");

const pause = (state: string, fields: Fields = {}): Fields => ({
  state,
  forced: false,
  words: { pausing: "Pausing…", paused: "Paused", resuming: "Resuming…" }[
    state
  ],
  askedAt: new Date().toISOString(),
  ...(state === "paused" && { pausedAt: new Date().toISOString() }),
  ...fields,
});

const OVER = { live: false, controllable: false };
const PAUSABLE = { pausable: true };
const RESUMABLE = {
  pausable: false,
  why: "not_live",
  resumable: true,
  locations: ["host"],
};
const RESUMING = { name: null, words: "Resuming…" };

const PAUSE = { label: "Pause", route: "pause", body: { force: false } };
const FORCE = { label: "Force pause", route: "pause", body: { force: true } };
const RESUME = { label: "Resume", route: "resume", body: {} };
const START = { label: "Resume", route: "resumed-start", body: {} };

const ENTRIES: {
  name: string;
  fields: Fields;
  controls: Fields;
  presses: { label: string; route: string; body: object }[];
  /** What is offered without being pressed here. */
  others?: string[];
  says?: string;
  end?: string;
}[] = [
  {
    name: "a session that can be paused",
    fields: {},
    controls: PAUSABLE,
    presses: [PAUSE, FORCE],
    end: "End session",
  },
  {
    name: "a pausing session",
    fields: { pause: pause("pausing") },
    controls: PAUSABLE,
    presses: [FORCE, RESUME],
    end: "End session",
  },
  {
    name: "a session with a forced pause under way",
    fields: { pause: pause("pausing", { forced: true }) },
    controls: PAUSABLE,
    presses: [RESUME],
    end: "End session",
  },
  {
    name: "a paused session",
    fields: { pause: pause("paused") },
    controls: PAUSABLE,
    presses: [RESUME],
    end: "End session",
  },
  {
    name: "a session that resumes by a typed message",
    fields: { pause: pause("resuming") },
    controls: PAUSABLE,
    presses: [],
    end: "End session",
  },
  {
    name: "a session that the launcher did not start",
    fields: {},
    controls: { pausable: false, why: "not_launched" },
    presses: [],
    says: "Cannot be paused from the board: not started with the launcher",
    end: "End session",
  },
  {
    name: "a session whose terminal takes no messages",
    fields: {},
    controls: { pausable: false, why: "takes_no_messages" },
    presses: [],
    says: "Cannot be paused from the board: its terminal takes no messages",
    end: "End session",
  },
  {
    name: "an ended session",
    fields: OVER,
    controls: RESUMABLE,
    presses: [START],
  },
  {
    name: "an ended session that can start in two places",
    fields: OVER,
    controls: { ...RESUMABLE, locations: ["host", "cage"] },
    presses: [START],
    others: ["Resume in…"],
  },
  {
    name: "a paused session that does not run",
    fields: { ...OVER, pause: pause("paused") },
    controls: RESUMABLE,
    presses: [START],
    end: "Give up the pause",
  },
  {
    name: "an ended session that cannot be resumed",
    fields: OVER,
    controls: {
      pausable: false,
      resumable: false,
      whyNotResumable: "no_conversation",
    },
    presses: [],
  },
];

for (const {
  name,
  fields,
  controls,
  presses,
  others = [],
  says,
  end,
} of ENTRIES)
  test(
    `the menu of ${name} has its entries in order, and each sends its request once`,
    { tag: "@any-size" },
    async ({ page, sessions }) => {
      const replies = await BoardReplies.of(page);
      const { sid } = await sessions.add();
      replies.change((reply) => changeSession(reply, sid, fields));
      await answerControls(page, sid, controls);
      const sent = await pressesSent(page);
      await page.goto(`/#${sid}`);
      await openSessionMenu(page);

      const menu = sessionMenu(page);
      const joins = fields.live === false ? [] : JOINS;
      await expect(entriesOf(menu)).toHaveText([
        ...presses.map(({ label }) => label),
        ...others,
        "Silence",
        ...joins,
        "Copy session ID",
        "Archive session",
        ...(end ? [end] : []),
      ]);
      if (says)
        await expect(menu.locator("#pause-actions .entry-says")).toHaveText(
          says,
        );

      const expected: Sent[] = [];
      for (const { label, route, body } of presses) {
        await menu.getByRole("button", { name: label, exact: true }).click();
        expected.push({ route, body });
        await expect(menu).toBeHidden();
        await expect(menuButton(page)).toBeFocused();
        await expect.poll(() => sent).toEqual(expected);
        await openSessionMenu(page);
      }
      expect(sent).toEqual(expected);
    },
  );

test(
  "what a forced pause does stands under its entry",
  { tag: "@any-size" },
  async ({ page, sessions }) => {
    const { sid } = await sessions.add();
    await answerControls(page, sid, PAUSABLE);
    await page.goto(`/#${sid}`);
    await openSessionMenu(page);
    const line =
      "Tells the session to wrap up now instead of finishing what it has in hand. It reads this when its running step ends.";
    await expect(page.locator("#force-pause-says")).toHaveText(line);
    await expect(
      page.locator("#session-force-pause"),
    ).toHaveAccessibleDescription(line);
  },
);

const ENDED_WORDS = /^Session ended, last active /;

const HEADS: {
  name: string;
  fields: Fields;
  controls: Fields;
  words: RegExp | string;
  resumes: boolean;
  why?: RegExp;
}[] = [
  {
    name: "a paused session",
    fields: { pause: pause("paused") },
    controls: PAUSABLE,
    words: /^Paused since \d{1,2}:\d{2}$/,
    resumes: true,
  },
  {
    name: "a paused session with background tasks",
    fields: { pause: pause("paused", { backgroundRunning: 2 }) },
    controls: PAUSABLE,
    words: /^Paused since \d{1,2}:\d{2}.*2 background tasks still run$/,
    resumes: true,
  },
  {
    name: "a session whose start is under way",
    fields: { ...OVER, resuming: RESUMING },
    controls: RESUMABLE,
    words: "Resuming…",
    resumes: false,
  },
  {
    name: "a session whose start failed",
    fields: {
      ...OVER,
      resumeFailed: {
        reason: "the shelf is locked",
        words: "Could not be resumed: the shelf is locked",
      },
    },
    controls: RESUMABLE,
    words: /^Could not be resumed: the shelf is locked/,
    resumes: true,
  },
  {
    name: "an ended session",
    fields: OVER,
    controls: RESUMABLE,
    words: ENDED_WORDS,
    resumes: true,
  },
  ...(
    [
      ["running", /^Its Claude Code still runs/],
      ["no_record", /^The board has no record/],
      ["directory_gone", /^Its directory is gone: \/work\/atlas$/],
      ["no_conversation", /^Its conversation is no longer on this PC\.$/],
    ] as const
  ).map(([kind, why]) => ({
    name: `an ended session that cannot be resumed (${kind})`,
    fields: OVER,
    controls: {
      pausable: false,
      resumable: false,
      whyNotResumable: kind,
      directory: "/work/atlas",
    },
    words: ENDED_WORDS,
    resumes: false,
    why,
  })),
];

for (const { name, fields, controls, words, resumes, why } of HEADS)
  test(`the head of ${name} says how it stands`, async ({
    page,
    isMobile,
    sessions,
  }) => {
    const replies = await BoardReplies.of(page);
    const { sid } = await sessions.add();
    replies.change((reply) => changeSession(reply, sid, fields));
    await answerControls(page, sid, controls);
    const sent = await pressesSent(page);
    await page.goto(`/#${sid}`);

    const head = page.locator("#session");
    const resume = head.getByRole("button", { name: "Resume", exact: true });
    /* What the controls bring comes after the board. */
    await expect(resume).toHaveCount(resumes ? 1 : 0);
    if (why) await expect(head.locator(".no-terminal")).toHaveText(why);
    else await expect(head.locator(".no-terminal")).toHaveCount(0);
    /* The parts of the line stand once more beside the whole of it. */
    await expect(head.locator(".state-label .visually-hidden")).toHaveText(
      words,
    );
    if (!resumes) return;

    await expect(resume).toBeInViewport({ ratio: 1 });
    if (isMobile)
      expect(
        (await rectangleOf(resume)).height,
        "the button's height",
      ).toBeGreaterThanOrEqual(44);
    await resume.click();
    await expect.poll(() => sent.length).toBe(1);
    expect(sent[0].route).toBe("live" in fields ? "resumed-start" : "resume");
  });

test("Resume arrives in a head that has held its room, and moves nothing below it", async ({
  page,
  sessions,
}) => {
  const replies = await BoardReplies.of(page);
  const { sid } = await sessions.add({
    items: {
      "loan-period": { kind: "decision", title: "How long is a loan?" },
    },
  });
  replies.change((reply) => changeSession(reply, sid, OVER));
  let release = () => {};
  const held = new Promise<void>((resolve) => (release = resolve));
  await page.route("**/api/session-controls", async (route) => {
    await held;
    await route.fulfill({ json: { sessions: { [sid]: RESUMABLE } } });
  });
  await page.goto(`/#${sid}`);

  const head = page.locator("#session");
  const resume = head.getByRole("button", { name: "Resume", exact: true });
  const below = () => rectangleOf(rowOf(page, "loan-period"));
  await expect(head.locator(".resume-room")).toBeAttached();
  await expect(resume).toHaveCount(0);
  const before = await below();

  release();
  await expect(resume).toBeVisible();
  await expect(head.locator(".resume-room")).toHaveCount(0);
  const after = await below();
  expect(Math.abs(after.top - before.top)).toBeLessThanOrEqual(1);
  expect(Math.abs(after.left - before.left)).toBeLessThanOrEqual(1);
});

test("the focus of the head's Resume stays beside it once the session goes on", async ({
  page,
  isMobile,
  sessions,
}) => {
  const replies = await BoardReplies.of(page);
  const { sid } = await sessions.add();
  const reads = (fields: Fields) =>
    replies.change((reply) => changeSession(reply, sid, fields));
  reads({ pause: pause("paused") });
  await answerControls(page, sid, PAUSABLE);
  const sent = await pressesSent(page);
  await page.goto(`/#${sid}`);
  const resume = page.locator("#head-resume");

  await resume.focus();
  await page.keyboard.press("Enter");
  await expect.poll(() => sent.length).toBe(1);
  await expect(resume).toBeFocused();
  reads({ pause: undefined });
  await expect(resume).toHaveCount(0);
  /* Under the bar a session at work leaves its header nothing to say. */
  await expect(
    isMobile ? menuButton(page) : page.locator("#session"),
  ).toBeFocused();
  await expect(sessionMenu(page)).toBeHidden();
  expect(sent).toEqual([{ route: "resume", body: {} }]);

  /* A button that no longer has the focus when it goes brings it nowhere. */
  reads({ pause: pause("paused") });
  await expect(resume).toBeVisible();
  await resume.focus();
  await resume.blur();
  reads({ pause: undefined });
  await expect(resume).toHaveCount(0);
  await expect(page.locator("body")).toBeFocused();
});

test("the words and the button of a paused session fit a narrow phone and a wide font", async ({
  page,
  isMobile,
  sessions,
}) => {
  test.skip(!isMobile, "only a phone is this narrow");
  const replies = await BoardReplies.of(page);
  const { sid } = await sessions.add();
  replies.change((reply) =>
    changeSession(reply, sid, {
      pause: pause("paused", { backgroundRunning: 2 }),
    }),
  );
  await answerControls(page, sid, PAUSABLE);
  await page.setViewportSize({ width: 320, height: 568 });
  await page.goto(`/#${sid}`);
  await useWideFont(page);

  const words = page.locator("#session .state-label");
  const resume = page.locator("#head-resume");
  await expect(words).toBeInViewport({ ratio: 1 });
  await expect(resume).toBeInViewport({ ratio: 1 });
  const { width, visibleWidth } = await scrollOf(resume);
  expect(width, "the button's words").toBeLessThanOrEqual(visibleWidth);
  expect(
    (await rectangleOf(resume)).top,
    "the button is under the words",
  ).toBeGreaterThanOrEqual((await rectangleOf(words)).bottom);
  await expectNoSidewaysScrolling(page);
});

/** The room between the words of a paused session and its button, and whether that is below them. */
/** Beside the words the room is that to what stands before the button on the line, which may be the
 * room of the session's figure. */
async function roomToResume(page: Page) {
  const words = await rectangleOf(page.locator("#session .state-label"));
  const { resume, before } = await page
    .locator("#head-resume")
    .evaluate((button) => ({
      resume: button.getBoundingClientRect().toJSON() as DOMRect,
      before: button.previousElementSibling!.getBoundingClientRect().right,
    }));
  const below = resume.top >= words.bottom;
  return {
    below,
    room: below ? resume.top - words.bottom : resume.left - before,
  };
}

test("the button of a paused session keeps the same room beside its words and below them", async ({
  page,
  isMobile,
  sessions,
}) => {
  const replies = await BoardReplies.of(page);
  const { sid } = await sessions.add();
  const pausedWith = (backgroundRunning: number) =>
    replies.change((reply) =>
      changeSession(reply, sid, {
        pause: pause("paused", { backgroundRunning }),
      }),
    );
  pausedWith(0);
  await answerControls(page, sid, PAUSABLE);
  await page.setViewportSize(
    isMobile ? { width: 320, height: 568 } : { width: 1133, height: 744 },
  );
  await page.goto(`/#${sid}`);
  await expect(page.locator("#head-resume")).toBeVisible();

  const beside = await roomToResume(page);
  expect(beside.below).toBe(false);
  expect(beside.room).toBeCloseTo(8, 0);

  pausedWith(2);
  await page.reload();
  await expect(page.locator("#session .state-label")).toContainText(
    "2 background tasks still run",
  );
  await useWideFont(page);
  await expect(page.locator("#head-resume")).toBeVisible();
  const below = await roomToResume(page);
  expect(below.below).toBe(true);
  /* On a desk the button shares its line with the figure, whose words are 2 px higher than what the
     button takes, and stands in the middle of it. */
  expect(below.room - beside.room).toBeCloseTo(isMobile ? 0 : 1, 0);

  if (isMobile) return;
  const glyph = await rectangleOf(page.locator("#session-mark"));
  const firstLine = await page
    .locator("#session .state-label")
    .evaluate((label) => {
      const { left, top } = label.getBoundingClientRect();
      const height = parseFloat(getComputedStyle(label).lineHeight);
      return { left, middle: top + height / 2 };
    });
  expect(glyph.right).toBeLessThanOrEqual(firstLine.left);
  expect((glyph.top + glyph.bottom) / 2).toBeCloseTo(firstLine.middle, 0);
});

test(
  "the id of a session without a record is copied from its head",
  { tag: "@any-size" },
  async ({ page, sessions }) => {
    const copied = await standInForClipboard(page);
    const replies = await BoardReplies.of(page);
    const { sid } = await sessions.add();
    replies.change((reply) => changeSession(reply, sid, OVER));
    await answerControls(page, sid, {
      pausable: false,
      resumable: false,
      whyNotResumable: "no_record",
    });
    await page.goto(`/#${sid}`);
    await expect(page.locator("#session .session-id code")).toHaveText(sid);
    const copy = page.locator("#session-id-copy");
    await copy.click();
    await expect(copy).toHaveText("Copied");
    expect(await copied()).toEqual([sid]);
  },
);

test("a refused press says why in the head, and in the menu while that is open", async ({
  page,
  sessions,
}) => {
  const { sid } = await sessions.add();
  await answerControls(page, sid, PAUSABLE);
  await pressesSent(page, { status: 503 });
  await page.goto(`/#${sid}`);
  await openSessionMenu(page);
  await page.locator("#session-pause").click();
  await expect(sessionMenu(page)).toBeHidden();

  const why = "The session did not answer, so nothing was sent. Try again.";
  const inHead = headReason(page);
  await expect(inHead).toHaveText(why);
  await expect(inHead).toHaveRole("alert");

  await openSessionMenu(page);
  const inMenu = sessionMenu(page).locator(".pause-reason");
  await expect(inMenu).toHaveText(why);
  await expect(inMenu).toHaveRole("alert");
  await expect(inHead).toHaveCount(0);
});

const DECISION = {
  "loan-period": { kind: "decision" as const, title: "How long?" },
};

test("a silenced session has a bell beside its name, and its counts are quiet", async ({
  page,
  isMobile,
  sessions,
}) => {
  const replies = await BoardReplies.of(page);
  /* With an initiative the places stand on a wide window as well. */
  const { sid } = await sessions.add({
    items: DECISION,
    initiative: {
      name: "catalogue-migration",
      phases: [{ title: "Card index", status: "in_progress" }],
    },
  });
  await answerControls(page, sid, PAUSABLE);
  let release!: () => void;
  const answered = new Promise<void>((resolve) => (release = resolve));
  const sent = await pressesSent(page, { answered });
  await page.goto(`/#${sid}`);

  const bell = page
    .locator(isMobile ? "#phone-bar" : "#session h1")
    .getByRole("img", { name: "silenced", exact: true });
  const count = page.locator("#place-items .count");
  await expect(count).toHaveText("1");
  await expect(count).not.toHaveClass(/quiet/);
  await expect(bell).toHaveCount(0);

  await openSessionMenu(page);
  const silence = page.locator("#session-silence");
  await silence.click();
  await expect(silence).toHaveText("Unsilence");
  await expect(silence).toBeFocused();
  await expect(sessionMenu(page)).toBeVisible();
  await expect(bell).toBeVisible();
  await expect(count).toHaveClass(/quiet/);

  /* The second press waits for the first one's answer, and the last one holds. */
  await silence.click();
  await expect(silence).toHaveText("Silence");
  await expect(bell).toHaveCount(0);
  expect(sent).toEqual([{ route: "silenced", body: { silenced: true } }]);
  release();
  await expect
    .poll(() => sent)
    .toEqual([
      { route: "silenced", body: { silenced: true } },
      { route: "silenced", body: { silenced: false } },
    ]);
  await closeSessionMenu(page);

  replies.change((reply) =>
    changeSession(reply, sid, {
      silenced: { since: new Date().toISOString() },
    }),
  );
  await expect(bell).toBeVisible();
  await expect(count).toHaveClass(/quiet/);
});

test("a silence that is not saved is taken back, and the menu and the head say so", async ({
  page,
  sessions,
}) => {
  const { sid } = await sessions.add();
  await answerControls(page, sid, PAUSABLE);
  await pressesSent(page, { status: 500 });
  await page.goto(`/#${sid}`);
  await openSessionMenu(page);
  const silence = page.locator("#session-silence");
  await silence.click();

  const why = "That change was not saved. Try again.";
  await expect(sessionMenu(page).locator(".pause-reason")).toHaveText(why);
  await expect(silence).toHaveText("Silence");
  await expect(silence).toBeFocused();
  await closeSessionMenu(page);
  await expect(headReason(page)).toHaveText(why);
});

test("over a server without session controls the menu and the head are as they were", async ({
  page,
  sessions,
}) => {
  const [live, ended] = await sessions.addAll([{}, { ended: true }]);
  await answerControls(page, live.sid, null);
  for (const { sid, entries } of [
    {
      sid: live.sid,
      entries: [...JOINS, "Copy session ID", "Archive session", "End session"],
    },
    { sid: ended.sid, entries: ["Copy session ID", "Archive session"] },
  ]) {
    const told = page.waitForResponse("**/api/session-controls");
    await page.goto(`/#${sid}`);
    /* A change of the address alone does not load the page anew. */
    await page.reload();
    await told;
    await openSessionMenu(page);
    await expect(entriesOf(sessionMenu(page))).toHaveText(entries);
    await closeSessionMenu(page);
    await expect(page.locator("#head-resume")).toHaveCount(0);
  }
});
