import type { Locator, Page } from "@playwright/test";

import {
  DEPLOY_OWNER,
  startBoard,
  ThrowawayRun,
} from "../../../scripts/lib/throwaway-board.mjs";
import { changeSession } from "./board-replies";
import { deployEntry, deployOffer, DeployQueue, pullUrl } from "./deploy-queue";
import { expectNoSidewaysScrolling } from "./initiative";
import { backButton, backToList } from "./navigation";
import { rowOf } from "./overview";
import { isAmber } from "./support/amber";
import { boardBinary } from "./support/board-binary";
import { inkOf, rectangleOf, scrollOf } from "./support/geometry";
import { expect, test as base, testOnKeptSession } from "./support/test";
import type { DeployHub, DeployJob } from "../../src/payloads";

/* The clock is installed for `queue.read()`. */
const test = testOnKeptSession.extend<{ queue: DeployQueue }>({
  queue: async ({ page, keptSession: _onTheBoard }, use) => {
    await page.clock.install();
    await use(await DeployQueue.of(page));
  },
});

const place = (page: Page) => page.locator("#deploys-place");
const entrySheet = (page: Page) => page.locator("#deploy-entry");
const entryButton = (page: Page, number: number) =>
  page.locator(`#deploy-row-ferry-${number}`);
/** The whole row of an entry, with what stands under its button. */
const entryRow = (page: Page, number: number) =>
  place(page).locator("li", { has: entryButton(page, number) });

const HELD = {
  section: "waiting",
  waits: "held",
  state: "deploying",
  hold: { before: "the production deploy", since: "2026-03-02T09:20:00Z" },
} as const;

test("the row says what there is, and only what waits for the user is amber", async ({
  page,
  queue,
  keptSession: { sid },
}) => {
  queue.offers = [deployOffer(sid, 45)];
  await page.goto("/");
  const row = page.locator("#tab-deploys");
  await expect(row).toContainText("1 offered");
  await expect(page.locator("#tabs .tab").first()).toHaveId("tab-deploys");
  expect(await isAmber(row), "offers call for nobody").toBe(false);

  queue.entries = [
    deployEntry(41, HELD),
    deployEntry(42, { section: "waiting", waits: "failed", state: "failed" }),
    deployEntry(43),
  ];
  await queue.read();
  await expect(row.locator(".line-part")).toHaveText([
    "2 wait for you",
    "1 under way",
    "1 offered",
  ]);
  await expect(row.locator(".count")).toHaveText("2");
  expect(await isAmber(row.locator(".count"))).toBe(true);
});

test("a server that knows no queue has no row for it", async ({
  page,
  queue,
  keptSession: { sid },
}) => {
  queue.known = false;
  await page.goto("/");
  await expect(page.locator(`#tab-${sid}`)).toBeAttached();
  await expect(page.locator("#tab-deploys")).toHaveCount(0);
});

test("the closed list leads to the deploys too", async ({
  page,
  queue,
  isMobile,
}) => {
  test.skip(isMobile, "a phone has no sessions column");
  queue.entries = [deployEntry(41, HELD)];
  await page.goto("/");
  await page.locator("#sessions-close").click();
  const entry = page.locator("#rail-tab-deploys");
  await expect(entry).toHaveAccessibleName("Deploys, 1 waits for you");
  await entry.click();
  await expect(place(page)).toBeVisible();
  await expect(entry).toHaveAttribute("aria-current", "true");
});

test("the place and an opened entry have addresses that Back and Forward follow", async ({
  page,
  queue,
}) => {
  queue.entries = [deployEntry(41)];
  await page.goto("/");
  await page.locator("#tab-deploys").click();
  await expect(page).toHaveURL(/#deploys$/);
  await expect(place(page)).toBeVisible();

  await entryButton(page, 41).click();
  await expect(page).toHaveURL(/#deploys\/ferry-41$/);
  await expect(entrySheet(page)).toBeVisible();

  await page.goBack();
  await expect(entrySheet(page)).toBeHidden();
  await expect(page).toHaveURL(/#deploys$/);
  await expect(place(page)).toBeVisible();

  await page.goForward();
  await expect(entrySheet(page)).toBeVisible();
  await page.reload();
  await expect(entrySheet(page)).toBeVisible();

  await entrySheet(page)
    .getByRole("button", { name: "Close", exact: true })
    .click();
  await expect(entrySheet(page)).toBeHidden();
  await expect(page).toHaveURL(/#deploys$/);
});

test("the deploys are no session: none is picked over them and nothing of one is drawn", async ({
  page,
  queue,
  keptSession: { sid },
}) => {
  await page.goto("/#deploys");
  await expect(place(page)).toContainText("Nothing is queued");
  await queue.read();
  await expect(page).toHaveURL(/#deploys$/);
  await expect(place(page)).toBeVisible();
  await expect(page.locator(`#tab-${sid}[aria-current="true"]`)).toHaveCount(0);
  for (const part of ["#session", "#places-bar", "#control", "#main-items"])
    await expect(page.locator(part), part).toBeHidden();
});

test("the words of an empty queue begin where the labels of its sections do", async ({
  page,
  queue,
}) => {
  const leftOfWords = (words: Locator) =>
    words.evaluate((element) => {
      const range = document.createRange();
      range.selectNodeContents(element);
      return range.getBoundingClientRect().left;
    });
  await page.goto("/#deploys");
  const empty = await leftOfWords(place(page).getByText("Nothing is queued"));

  queue.entries = [deployEntry(41)];
  await queue.read();
  const label = page.locator("#deploys-under-way .grouped-label");
  expect(empty).toBeCloseTo(await leftOfWords(label), 0);
});

test("the words while the queue is read stand where those of an empty queue do", async ({
  page,
}) => {
  let answer = () => {};
  const asked = new Promise<void>((resolve) => {
    answer = resolve;
  });
  await page.route("**/api/deploys", async (route) => {
    await asked;
    await route.fallback();
  });
  await page.goto("/#deploys");
  const words = place(page).locator(".deploys-queue > .empty.items-empty");
  await expect(words).toHaveText("Reading the deploys…");
  const reading = await words.boundingBox();

  answer();
  await expect(words).toHaveText("Nothing is queued");
  expect(reading?.x).toBe((await words.boundingBox())?.x);
});

test("what stands under a numbered row begins where its title does", async ({
  page,
  queue,
}) => {
  queue.entries = [
    deployEntry(41, {
      note: { text: "after lunch", at: "2026-03-02T09:00:00Z" },
      hubNote: "It waits for the tests.",
    }),
  ];
  await page.goto("/#deploys");
  const row = entryRow(page, 41);
  const title = await row.locator(".grouped-title").boundingBox();
  const below = row.locator(".grouped-below > p");
  await expect(below).toHaveCount(2);
  for (const words of await below.all())
    expect((await words.boundingBox())?.x).toBeCloseTo(title?.x ?? 0, 1);
});

test("the environment of a run stays beside its chip, and no state is said twice", async ({
  page,
  queue,
}) => {
  queue.entries = [
    deployEntry(41, {
      ...HELD,
      runs: [{ state: "waiting_approval", stage: "staging" }],
    }),
    deployEntry(42, {
      section: "waiting",
      waits: "failed",
      state: "failed",
      runs: [{ state: "failed", stage: "staging" }],
    }),
  ];
  await page.setViewportSize({ width: 375, height: 667 });
  await page.goto("/#deploys");
  const run = entryRow(page, 41).locator(".deploy-run");
  const stage = await run.getByText("staging").boundingBox();
  const chip = await run.getByText("Awaiting approval").boundingBox();
  const middle = (box: typeof stage) => (box ? box.y + box.height / 2 : NaN);
  expect(Math.abs(middle(stage) - middle(chip))).toBeLessThan(4);

  await expect(entryRow(page, 42).locator(".chip")).toHaveText(["Failed"]);
  await expect(entryRow(page, 42)).toContainText("staging");
});

test("the queue stands in its sections, and the deployed end is folded", async ({
  page,
  queue,
  keptSession: { sid, title },
}) => {
  queue.offers = [deployOffer(sid, 45)];
  queue.entries = [
    deployEntry(41, {
      ...HELD,
      note: { text: "stop before production", at: "2026-03-02T09:00:00Z" },
    }),
    deployEntry(42, {
      section: "waiting",
      waits: "asks",
      state: "needs_you",
      hubNote: "Two checks <b>fail</b>.",
      question: { sid, item: "which-check" },
    }),
    deployEntry(43, { state: "merging", requestedBy: "hub" }),
    deployEntry(44),
    ...[51, 52, 53, 54, 55, 56, 57].map((number) =>
      deployEntry(number, {
        section: "deployed",
        state: "succeeded",
        finishedAt: `2026-03-01T10:${number}:00Z`,
      }),
    ),
  ];
  await page.goto("/#deploys");

  const waiting = page.locator("#deploys-waiting");
  await expect(waiting).toContainText("Waiting for you");
  await expect(entryRow(page, 41)).toContainText(
    "Waiting for your signal before: the production deploy",
  );
  await expect(entryRow(page, 41)).toContainText(
    "Your note: stop before production",
  );
  await expect(entryRow(page, 42)).toContainText(
    "The hub: Two checks <b>fail</b>.",
  );
  await expect(
    waiting.getByRole("link", { name: "Open the hub's question" }),
  ).toHaveAttribute("href", `#${sid}/item/which-check`);
  await expect(waiting).not.toContainText("offered by");
  const offered = page.locator("#deploys-offered");
  await expect(offered.locator(".grouped-label")).toHaveText("Offered");
  await expect(offered).toContainText(`offered by ${title}`);
  const sections = place(page).locator(".deploys-queue .grouped[id]");
  expect(
    (await sections.evaluateAll((all) => all.map(({ id }) => id))).slice(0, 3),
  ).toEqual(["deploys-waiting", "deploys-offered", "deploys-under-way"]);

  const underWay = page.locator("#deploys-under-way button.grouped-row");
  await expect(underWay).toHaveCount(2);
  await expect(underWay.first()).toHaveId("deploy-row-ferry-43");
  await expect(entryRow(page, 43)).toContainText("Added in the hub's terminal");

  const deployed = page.locator('#deploys-deployed [id^="deploy-row-"]');
  await expect(page.locator("#deploys-deployed")).toBeVisible();
  await expect(deployed).toHaveCount(0);
  await page.locator("#deploys-deployed-toggle").click();
  await expect(deployed).toHaveCount(5);
  await expect(deployed.first()).toHaveId("deploy-row-ferry-57");
  await page.getByRole("button", { name: "Show 2 more" }).click();
  await expect(deployed).toHaveCount(7);
});

test("the line of the hub says how it is, and offers a start only where the server does", async ({
  page,
  queue,
  keptSession: { sid, title },
}) => {
  const states: { hub: DeployHub; says: string | RegExp }[] = [
    {
      hub: { state: "none", needing: 2, canStart: true },
      says: "No hub runs. 2 deployments need one.",
    },
    {
      hub: { state: "starting", needing: 1, canStart: false },
      says: "Hub starting…",
    },
    {
      hub: {
        state: "running",
        sid,
        title,
        location: "host",
        since: "2026-03-02T08:00:00Z",
        needing: 0,
        canStart: false,
      },
      says: /Hub: running since .+, on the host/,
    },
    {
      hub: { state: "paused", sid, title, needing: 0, canStart: false },
      says: "Hub: paused",
    },
    {
      hub: {
        state: "failed",
        needing: 1,
        canStart: true,
        problem: "The hub ended at once.",
      },
      says: "The hub ended at once.",
    },
    {
      hub: { state: "keyless", sid, title, needing: 1, canStart: true },
      says: "This hub has no key of its own; start a fresh one",
    },
  ];
  await page.goto("/#deploys");
  const line = page.locator("#deploys-hub");
  for (const { hub, says } of states) {
    queue.hub = hub;
    await queue.read();
    await expect(line).toContainText(says);
    await expect(page.locator("#deploys-start-hub")).toHaveCount(
      hub.canStart ? 1 : 0,
    );
    await expect(line.locator(".deploy-session")).toHaveCount(hub.sid ? 1 : 0);
  }

  await line
    .getByRole("button", { name: "Open the hub's session", exact: true })
    .click();
  await expect(page).toHaveURL(new RegExp(`#${sid}$`));
  await expect(place(page)).toBeHidden();
});

test("a hub is started, and a session that says it is the hub is accepted", async ({
  page,
  queue,
  keptSession: { sid, title },
}) => {
  await page.goto("/#deploys");
  await page.locator("#deploys-start-hub").click();
  await expect
    .poll(() => queue.sent)
    .toEqual([{ path: "/api/deploys/hub/start", body: {} }]);

  const toAccept = { sid, title };
  queue.hub = {
    state: "declared",
    sid,
    title,
    needing: 0,
    canStart: false,
    toAccept,
  };
  await queue.read();
  const line = page.locator("#deploys-hub");
  await expect(line).toContainText("No hub is accepted yet.");
  await expect(
    line.getByRole("button", { name: "Open the hub's session", exact: true }),
  ).toBeVisible();
  await expect(
    page.getByText(`Session ${title} says it is the hub`),
  ).toHaveCount(1);
  await expect(page.locator("#deploys-waiting")).toContainText(
    `Session ${title} says it is the hub`,
  );

  queue.hub = { state: "running", needing: 0, canStart: false, toAccept };
  await queue.read();
  await expect(page.locator("#deploys-hub")).toContainText("Hub: running");
  await expect(page.locator("#tab-deploys .count")).toHaveText("1");
  await page
    .locator("#deploys-waiting")
    .getByRole("button", { name: "Accept", exact: true })
    .click();
  await expect
    .poll(() => queue.sent.at(-1))
    .toEqual({ path: "/api/deploys/hub/accept", body: { sid } });
});

test("each press on an entry and on an offer sends its own request", async ({
  page,
  queue,
  keptSession: { sid },
}) => {
  const note = { text: "wait for my signal", at: "2026-03-02T09:00:00Z" };
  const failed = {
    section: "waiting",
    waits: "failed",
    state: "failed",
  } as const;
  queue.entries = [
    deployEntry(41, { ...HELD, can: ["go_on"] }),
    deployEntry(42, {
      section: "waiting",
      waits: "note_unread",
      state: "requested",
      note,
      can: ["note"],
    }),
    deployEntry(43, { ...failed, note, can: ["deploy_again"] }),
    deployEntry(44, { ...failed, can: ["deploy_again"] }),
  ];
  queue.offers = [deployOffer(sid, 45)];
  await page.goto("/#deploys");

  const presses = [
    {
      number: 41,
      name: "Go on",
      sends: { path: "/api/deploys/ferry-41/go-on", body: {} },
    },
    {
      number: 42,
      name: "Deploy without the note",
      sends: { path: "/api/deploys/ferry-42/note", body: { note: null } },
    },
    {
      number: 43,
      name: "Deploy again",
      sends: {
        path: "/api/deploy-requests",
        body: { url: pullUrl(43), note: note.text },
      },
    },
    {
      number: 44,
      name: "Deploy again",
      sends: { path: "/api/deploy-requests", body: { url: pullUrl(44) } },
    },
  ];
  const form = page.locator("#deploy-form");
  const sendForm = async (noteShown: string) => {
    await expect(form.getByRole("textbox")).toHaveValue(noteShown);
    await form.getByRole("button", { name: "Deploy", exact: true }).click();
    await expect(form).toBeHidden();
  };
  for (const { number, name, sends } of presses) {
    await entryRow(page, number)
      .getByRole("button", { name, exact: true })
      .click();
    if (name === "Deploy again") await sendForm(sends.body.note ?? "");
    await expect.poll(() => queue.sent.at(-1), name).toEqual(sends);
  }
  await place(page)
    .getByRole("button", { name: "Deploy ferry-times#45", exact: true })
    .click();
  await sendForm("");
  await expect
    .poll(() => queue.sent.at(-1))
    .toEqual({ path: "/api/deploy-requests", body: { url: pullUrl(45) } });
  expect(queue.sent).toHaveLength(presses.length + 1);
});

test("a press that ends an entry asks once and says what it does not stop", async ({
  page,
  queue,
}) => {
  queue.entries = [
    deployEntry(41, {
      section: "waiting",
      waits: "failed",
      state: "failed",
      can: ["give_up"],
    }),
    deployEntry(42, { state: "requested", can: ["call_off"] }),
  ];
  await page.goto("/#deploys");
  await expect(
    entryRow(page, 41).getByRole("button", { name: "Give up", exact: true }),
  ).toBeVisible();
  await expect(
    entryRow(page, 42).getByRole("button", { name: "Call off", exact: true }),
  ).toHaveCount(0);
  for (const [number, name, inSheet] of [
    [41, "Give up", false],
    [42, "Call off", true],
  ] as const) {
    if (inSheet) await entryButton(page, number).click();
    const shown = inSheet ? entrySheet(page) : entryRow(page, number);
    const press = shown.getByRole("button", { name, exact: true });
    const question = shown.getByRole("button", {
      name: `${name} ferry-times#${number}?`,
      exact: true,
    });
    const before = queue.sent.length;
    await press.click();
    await expect(question).toBeVisible();
    await expect(shown).toContainText("A pipeline that runs is not stopped.");
    await shown.getByRole("button", { name: "Cancel", exact: true }).click();
    await expect(question).toHaveCount(0);
    expect(queue.sent, "nothing is sent before the answer").toHaveLength(
      before,
    );

    await press.click();
    await question.click();
    await expect
      .poll(() => queue.sent.slice(before))
      .toEqual([{ path: `/api/deploys/ferry-${number}/call-off`, body: {} }]);
  }
});

test("a refusal stands by its entry, and a failed read keeps the queue in sight", async ({
  page,
  queue,
}) => {
  queue.entries = [deployEntry(41, { ...HELD, can: ["go_on"] })];
  await page.goto("/#deploys");
  queue.refusal = "The entry is not held any more.";
  await entryRow(page, 41)
    .getByRole("button", { name: "Go on", exact: true })
    .click();
  await expect(entryRow(page, 41)).toContainText(queue.refusal);

  queue.unreadable = "the queue is damaged";
  await queue.read();
  const failure = page.locator("#deploys-failed");
  await expect(failure).toHaveText(
    "The deploys could not be read: the queue is damaged",
  );
  await expect(entryButton(page, 41)).toBeVisible();

  queue.unreadable = "";
  await queue.read();
  await expect(failure).toHaveCount(0);
});

test("the sheet of an entry shows its runs and lines, and sends a line again", async ({
  page,
  queue,
}) => {
  queue.entries = [
    deployEntry(41, {
      state: "deploying",
      runs: [
        {
          url: "https://github.com/harbour/ferry-times/actions/runs/7",
          label: "Release",
          state: "running",
          stage: "staging",
        },
      ],
      signals: [{ at: "2026-03-02T09:30:00Z", before: "the staging deploy" }],
      lines: [
        { kind: "requested", state: "confirmed", at: "2026-03-02T09:01:00Z" },
        { kind: "go_on", state: "unconfirmed", at: "2026-03-02T09:31:00Z" },
      ],
      can: ["resend"],
    }),
  ];
  await page.goto("/#deploys/ferry-41");
  const sheet = entrySheet(page);
  await expect(sheet.locator("h2")).toHaveText("Timetable 41");
  await expect(
    sheet.getByRole("link", { name: "Open ferry-times#41" }),
  ).toHaveAttribute("href", pullUrl(41));
  await expect(sheet.getByRole("link", { name: "Release" })).toBeVisible();
  await expect(sheet).toContainText("Go on, before: the staging deploy");
  await expect(sheet).toContainText("Request: received");
  await expect(sheet).toContainText(
    /Go on: sent \d+\sd\sago, not confirmed(?! yet)/,
  );

  await sheet.getByRole("button", { name: "Send again", exact: true }).click();
  await expect
    .poll(() => queue.sent)
    .toEqual([{ path: "/api/deploys/ferry-41/resend", body: {} }]);
});

async function expectNoSidewaysScrollOf(page: Page, ...parts: string[]) {
  for (const part of ["html", "#page-pane", ...parts]) {
    const { width, visibleWidth } = await scrollOf(page.locator(part));
    expect(width, part).toBeLessThanOrEqual(visibleWidth);
  }
}

/* At a desk the groups reach past the place into the padding of the pane, to end where the header
   does, so only at a phone does the place itself hold them. */
const placeAtPhone = (isMobile: boolean) =>
  isMobile ? ["#deploys-place"] : [];

const RUN_URL = "https://github.com/harbour/ferry-times/actions/runs/9";

/* The room between buttons one under another, which also stands above a button under a line. */
const BUTTON_ROOM = 8;

async function expectRoomBetween(above: Locator, button: Locator) {
  const upper = await rectangleOf(above);
  const lower = await rectangleOf(button);
  expect(lower.top - upper.bottom).toBeGreaterThanOrEqual(BUTTON_ROOM - 0.5);
}

test("the sheet lists the lines about GitHub, and who waits as the way to the session", async ({
  page,
  queue,
  isMobile,
  keptSession: { sid, title },
}) => {
  const at = "2026-03-02T09:30:00Z";
  queue.hub = { state: "running", needing: 0, canStart: false, lines: true };
  queue.entries = [
    deployEntry(41, {
      state: "deploying",
      lines: [
        { kind: "ready_to_merge", state: "confirmed", at },
        {
          kind: "gate_waiting",
          state: "unconfirmed",
          at: "2026-03-02T09:31:00Z",
          url: RUN_URL,
        },
      ],
      waiting: [
        { sid, title, for: "deployed", since: at },
        { sid: "gone", title: "Quay survey", for: "merged", since: at },
      ],
      can: ["resend"],
    }),
  ];
  if (isMobile) await page.setViewportSize({ width: 375, height: 667 });
  await page.goto("/#deploys/ferry-41");

  const sheet = entrySheet(page);
  await expect(sheet).toContainText("Ready to merge: received");
  await expect(sheet).toContainText(
    /Gate waiting: sent \d+\sd\sago, not confirmed(?! yet)/,
  );
  await expect(
    sheet.getByRole("link", { name: "Gate waiting" }),
  ).toHaveAttribute("href", RUN_URL);
  await expect(sheet.getByRole("link", { name: "Ready to merge" })).toHaveCount(
    0,
  );
  await expect(
    sheet.getByRole("button", { name: "Send again", exact: true }),
  ).toHaveCount(1);
  await expect(sheet).toContainText("waits until it is deployed");
  await expect(sheet).toContainText("waits until it is merged");
  await expectNoSidewaysScrollOf(page, "#deploy-entry");
  await expectRoomBetween(
    sheet.getByRole("button", { name: title, exact: true }),
    sheet.getByRole("button", { name: "Quay survey", exact: true }),
  );
  await expectRoomBetween(
    sheet.getByRole("listitem").filter({ hasText: "Gate waiting" }),
    sheet.getByRole("button", { name: "Send again", exact: true }),
  );

  await sheet.getByRole("button", { name: title, exact: true }).click();
  await expect(page).toHaveURL(new RegExp(`#${sid}$`));
});

test("an entry that needs a hub says for what, with the start of one at hand", async ({
  page,
  queue,
  isMobile,
}) => {
  queue.hub = { state: "none", needing: 3, canStart: true };
  queue.entries = (["ready_to_merge", "gate", "failed"] as const).map(
    (needs, index) =>
      deployEntry(41 + index, {
        section: "waiting",
        waits: "needs_hub",
        needs,
      }),
  );
  if (isMobile) await page.setViewportSize({ width: 375, height: 667 });
  await page.goto("/#deploys");

  const waiting = page.locator("#deploys-waiting");
  for (const words of ["ready to merge", "a gate waits", "a run failed"])
    await expect(waiting).toContainText("Needs a hub: " + words);
  await expect(
    place(page).getByRole("button", { name: "Start a hub" }),
  ).toBeVisible();
  await expectNoSidewaysScrollOf(page, ...placeAtPhone(isMobile));
});

test("a followed pull request is listed under the queue, with no press", async ({
  page,
  queue,
  isMobile,
  keptSession: { sid, title },
}) => {
  queue.entries = [deployEntry(41)];
  queue.followed = [
    {
      url: pullUrl(47),
      owner: "harbour",
      repo: "ferry-times",
      number: 47,
      title: "Add a quay",
      standing: { kind: "deploying", job: "Build" },
      runs: [
        {
          url: RUN_URL,
          name: "Release",
          jobs: [{ name: "Build", state: "running" }],
        },
      ],
      waiting: [{ sid, title, for: "deployed", since: "2026-03-02T09:00:00Z" }],
    },
  ];
  if (isMobile) await page.setViewportSize({ width: 375, height: 667 });
  await page.goto("/#deploys");

  const followed = page.locator("#deploys-followed");
  await expect(place(page)).toContainText(
    "Not queued: followed for a waiting session",
  );
  await expect(followed).toContainText("Add a quay");
  await expect(followed).toContainText("ferry-times#47");
  await expect(followed).toContainText("GitHub: Build is running");
  await expect(followed).toContainText("waits until it is deployed");
  await expect(followed.getByRole("button")).toHaveText([title]);
  await expectNoSidewaysScrollOf(page, ...placeAtPhone(isMobile));
  await expectRoomBetween(
    followed.getByText("GitHub: Build is running"),
    followed.getByRole("button", { name: title, exact: true }),
  );

  await followed.getByRole("button", { name: title, exact: true }).click();
  await expect(page).toHaveURL(new RegExp(`#${sid}$`));
});

test("a hub without lines changes nothing, and unknown words stand as written", async ({
  page,
  queue,
}) => {
  queue.hub = { state: "running", needing: 0, canStart: false };
  queue.entries = [
    deployEntry(41, {
      section: "waiting",
      waits: "needs_hub",
      needs: "resting",
      lines: [
        { kind: "requested", state: "confirmed", at: "2026-03-02T09:01:00Z" },
        { kind: "resting", state: "lost", at: "2026-03-02T09:02:00Z" },
      ],
    }),
  ];
  await page.goto("/#deploys/ferry-41");

  const sheet = entrySheet(page);
  await expect(sheet).toContainText("It needs a hub.");
  await expect(sheet).toContainText("Request: received");
  await expect(sheet).toContainText("resting: lost");
  await expect(sheet).not.toContainText("Who waits");
  await expect(page.locator("#deploys-followed")).toHaveCount(0);
});

const minutesFromNow = (minutes: number) =>
  new Date(Date.now() + minutes * 60000).toISOString();

const runUrl = (id: number) =>
  `https://github.com/harbour/ferry-times/actions/runs/${id}`;

test("the steps of a deployment stand in a line that keeps the running one in sight", async ({
  page,
  queue,
  isMobile,
}) => {
  const long = "Ship-to-every-island-of-the-bay-".repeat(8);
  const ended = (name: string) => ({
    name,
    state: "succeeded",
    startedAt: minutesFromNow(-20),
    finishedAt: minutesFromNow(-17),
  });
  const running = { state: "running", startedAt: minutesFromNow(-2.5) };
  const expected = { name: "Smoke", state: "expected" };
  queue.entries = [
    deployEntry(41, {
      state: "deploying",
      eta: minutesFromNow(29.5),
      runs: [
        {
          name: "Release",
          jobs: [ended("Build"), { name: "Ship", ...running }, expected],
        },
      ],
    }),
    deployEntry(42, {
      state: "deploying",
      runs: [
        {
          name: "Release",
          jobs: [
            ...["Build", "Test", "Package", "Upload"].map((name) =>
              ended(`${name} the timetable of the bay`),
            ),
            { name: long, ...running },
            expected,
          ],
        },
        { name: "Docs", jobs: [ended("Docs")] },
      ],
    }),
    deployEntry(43, {
      state: "deploying",
      runs: [
        {
          name: "Release",
          jobs: [
            { name: "Ship", state: "waiting_approval", environment: "bay" },
          ],
        },
      ],
    }),
  ];
  await page.goto("/#deploys");

  const short = entryRow(page, 41);
  await expect(short).toContainText("about 30 min left");
  await expect(short.locator(".deploy-steps > .visually-hidden")).toHaveText(
    /^Steps: Build, succeeded, 3 min; Ship, running, 2 min.*; Smoke, expected\.$/,
  );
  const current = short.locator(".deploy-step.current");
  await expect(current.getByText("Ship", { exact: true })).toBeVisible();
  for (const words of ["Build", "Smoke", "expected"]) {
    const other = short
      .locator(".deploy-step:not(.current)")
      .getByText(words, { exact: true });
    await expect(other, words).toBeVisible({ visible: !isMobile });
  }
  await expect(short.locator(".deploy-step .grouped-mark:visible")).toHaveCount(
    3,
  );
  await expect(
    entryRow(page, 43)
      .locator(".deploy-step.current")
      .getByText("awaiting approval: bay", { exact: true }),
  ).toBeVisible();

  const crowded = entryRow(page, 42);
  const steps = crowded.locator(".deploy-steps-line");
  const crowdedStep = crowded.locator(".deploy-step.current");
  const line = await rectangleOf(steps);
  const shown = await rectangleOf(crowdedStep);
  await expect(crowdedStep.getByText(long, { exact: true })).toBeVisible();
  if (isMobile)
    expect((await inkOf(crowdedStep, steps)).cutOff).toBeLessThanOrEqual(0.5);
  else expect(line.height).toBeLessThan(30);
  expect(shown.width).toBeGreaterThan(100);
  expect(shown.left).toBeGreaterThanOrEqual(line.left - 1);
  expect(shown.right).toBeLessThanOrEqual(line.right + 1);
  await expect(crowded.getByText("+1 run", { exact: true })).toBeVisible();
  expect(line.right).toBeLessThanOrEqual((await rectangleOf(crowded)).right);
  await expectNoSidewaysScrolling(page);
});

/** The jobs of a deployment whose third step is under way, as `current` says. */
const fiveJobs = (
  current: Partial<DeployJob> & Pick<DeployJob, "state">,
): DeployJob[] => [
  {
    name: "Build",
    state: "succeeded",
    startedAt: minutesFromNow(-9),
    finishedAt: minutesFromNow(-8),
  },
  {
    name: "Test",
    state: "succeeded",
    startedAt: minutesFromNow(-8),
    finishedAt: minutesFromNow(-6),
  },
  { name: "Deploy to staging", ...current },
  { name: "Smoke test", state: "expected" },
  { name: "Deploy to production", state: "expected" },
];

/** Where the steps of a row and their drawings are, in the order in which they run, from the left
 * edge of their line. A step is shown when it is on the line that is in sight. */
const stepsOf = (row: Locator) =>
  row.locator(".deploy-steps-line").evaluate((line) => {
    const edges = line.getBoundingClientRect();
    const steps = [...line.querySelectorAll(".deploy-step")].map((step) => {
      const box = step.getBoundingClientRect();
      const drawing = step.querySelector("svg")!.getBoundingClientRect();
      return {
        name: step.querySelector(".deploy-step-name")!.textContent,
        isCurrent: step.classList.contains("current"),
        isShown: box.top < edges.bottom - 1 && box.right > edges.left,
        /* Ends where what holds it does: the steps after the current one have a box of their own. */
        isWhole:
          box.right <= step.parentElement!.getBoundingClientRect().right + 0.5,
        left: box.left - edges.left,
        right: box.right - edges.left,
        width: box.width,
        drawing: {
          left: drawing.left - edges.left,
          right: drawing.right - edges.left,
          top: drawing.top - edges.top,
          width: drawing.width,
          height: drawing.height,
        },
      };
    });
    /* The line is filled from its right end, so the earlier steps follow the others there. */
    const earlier = line.querySelectorAll(":scope > .deploy-step").length;
    const inOrder = [
      ...steps.slice(steps.length - earlier).reverse(),
      ...steps.slice(0, steps.length - earlier),
    ];
    const gap = parseFloat(getComputedStyle(line).columnGap);
    const hint = (side: string) => {
      const said = line.parentElement!.querySelector(
        `.deploy-steps-left-out.${side}`,
      )!;
      const box = said.getBoundingClientRect();
      return {
        words: said.textContent!,
        right: box.right - edges.left,
        width: box.width,
      };
    };
    return {
      width: edges.width,
      gap,
      steps: inOrder,
      earlier: hint("earlier"),
      later: hint("later"),
    };
  });

/** What the hints of a line of steps have to say of what is out of its sight. */
const leftOut = ({ steps }: Awaited<ReturnType<typeof stepsOf>>) => {
  const at = steps.findIndex(({ isCurrent }) => isCurrent);
  const words = (hidden: typeof steps, side: string) => {
    const { length } = hidden.filter(({ isShown }) => !isShown);
    return length ? `+${length} ${side}` : "";
  };
  return {
    earlier: words(steps.slice(0, at), "earlier"),
    later: words(steps.slice(at + 1), "later"),
  };
};

/** The line once its hints say what is out of its sight, which follows a change of width. */
async function settledSteps(row: Locator) {
  await expect(async () => {
    const line = await stepsOf(row);
    expect({
      earlier: line.earlier.words,
      later: line.later.words,
    }).toEqual(leftOut(line));
  }).toPass();
  return stepsOf(row);
}

test("a line of steps shows each step whole or not at all, and all that have room", async ({
  page,
  queue,
  isMobile,
}) => {
  test.skip(isMobile, "a phone shows the names of the others as marks");
  const states = [
    { state: "running", startedAt: minutesFromNow(-2.5) },
    { state: "waiting_approval", environment: "staging" },
    { state: "queued" },
    { state: "failed" },
  ];
  queue.entries = states.map((current, index) =>
    deployEntry(41 + index, {
      state: "deploying",
      runs: [{ name: "Release", jobs: fiveJobs(current) }],
    }),
  );
  await page.goto("/#deploys");
  await expect(entryRow(page, 41).locator(".deploy-step")).toHaveCount(5);
  const counts = new Set<number>();
  const said = new Set<string>();
  for (let width = 720; width <= 1680; width += 60) {
    await page.setViewportSize({ width, height: 900 });
    for (const [index, { state }] of states.entries()) {
      const where = `${state} at ${width} px`;
      const line = await settledSteps(entryRow(page, 41 + index));
      said.add(line.earlier.words);
      const shown = line.steps.filter(({ isShown }) => isShown);
      counts.add(shown.length);
      expect(shown.some(({ isCurrent }) => isCurrent)).toBe(true);
      for (const { name, left, right, drawing, isWhole } of shown) {
        const step = `${name}, ${where}`;
        expect(isWhole, step).toBe(true);
        expect(left, step).toBeGreaterThanOrEqual(-0.5);
        expect(right, step).toBeLessThanOrEqual(line.width + 0.5);
        expect(drawing.left, step).toBeGreaterThanOrEqual(-0.5);
      }
      const at = line.steps.findIndex(({ isCurrent }) => isCurrent);
      const hiddenAfter = line.steps.slice(at).find(({ isShown }) => !isShown);
      if (hiddenAfter)
        expect(shown[0].isCurrent, `the first go first, ${where}`).toBe(true);
      const next =
        hiddenAfter ??
        line.steps.slice(0, at).findLast(({ isShown }) => !isShown);
      if (!next) continue;
      const taken =
        Math.max(...shown.map(({ right }) => right)) +
        (line.later.words ? line.gap + line.later.width : 0);
      expect(
        line.gap + next.width,
        `no room for ${next.name}, ${where}`,
      ).toBeGreaterThan(line.width - taken);
    }
  }
  expect(counts.size, "the widths tell lines apart").toBeGreaterThan(1);
  expect([...said].filter(Boolean).length, "earlier steps").toBeGreaterThan(0);
});

test("a line of steps says how many it leaves out, and never at the cost of the current one", async ({
  page,
  queue,
  isMobile,
}) => {
  test.skip(isMobile, "a phone leaves no step out");
  const errors: string[] = [];
  page.on("pageerror", (error) => errors.push(error.message));
  const step = (name: string, state: string) => ({ name, state });
  const long = (name: string) => `${name} the timetable of the bay`;
  queue.entries = [
    deployEntry(41, {
      state: "deploying",
      runs: [
        {
          name: "Release",
          jobs: [
            ...["Build", "Test"].map((name) => step(long(name), "succeeded")),
            step("Ship", "running"),
            ...["Smoke", "Announce", "Tidy"].map((name) =>
              step(long(name), "expected"),
            ),
          ],
        },
      ],
    }),
  ];
  await page.goto("/#deploys");
  const row = entryRow(page, 41);
  const current = row.locator(".deploy-step.current");
  await expect(current).toBeVisible();
  const said = new Set<string>();
  for (let width = 720; width <= 1680; width += 30) {
    await page.setViewportSize({ width, height: 900 });
    const where = `at ${width} px`;
    const line = await settledSteps(row);
    said.add(line.later.words);
    for (const { name, isShown, isWhole } of line.steps)
      if (isShown) expect(isWhole, `${name}, ${where}`).toBe(true);
    const { cutOff } = await inkOf(current, row.locator(".deploy-steps-line"));
    expect(cutOff, where).toBeLessThanOrEqual(0.5);
    for (let read = 0; read < 3; read++) {
      const again = await stepsOf(row);
      expect([again.earlier.words, again.later.words], where).toEqual([
        line.earlier.words,
        line.later.words,
      ]);
    }
  }
  expect([...said].filter(Boolean).length, "later steps").toBeGreaterThan(0);
  expect(errors).toEqual([]);
});

test("the row of a guessed run says that it was guessed", async ({
  page,
  queue,
  isMobile,
}) => {
  const runs = (attachedBy: "commit" | "guess") => [
    { name: "Release", attachedBy, jobs: fiveJobs({ state: "running" }) },
  ];
  queue.entries = [
    deployEntry(41, { state: "deploying", runs: runs("guess") }),
    deployEntry(42, { state: "deploying", runs: runs("commit") }),
  ];
  if (isMobile) await page.setViewportSize({ width: 375, height: 667 });
  await page.goto("/#deploys");

  const guessed = entryRow(page, 41);
  const words = guessed.getByText("matched by guess", { exact: true });
  await expect(words).toBeVisible();
  await expect(guessed.locator(".deploy-steps > .visually-hidden")).toHaveText(
    /^Steps, matched by guess: Build, /,
  );
  const said = await rectangleOf(words);
  expect(said.right).toBeLessThanOrEqual((await rectangleOf(guessed)).right);
  const { cutOff } = await inkOf(
    guessed.locator(".deploy-step.current"),
    guessed.locator(".deploy-steps-line"),
  );
  expect(cutOff).toBeLessThanOrEqual(0.5);
  await expect(entryRow(page, 42)).not.toContainText("guess");
  await expectNoSidewaysScrolling(page);
});

test("on a phone the current step is said whole, and no mark touches another", async ({
  page,
  queue,
  isMobile,
}) => {
  test.skip(!isMobile, "the desk has one line");
  const name = "Deploy the timetable to every island of the bay in turn";
  const states = [
    { state: "running", startedAt: minutesFromNow(-2.5) },
    { state: "waiting_approval", environment: "production" },
    { state: "queued" },
    { state: "failed" },
  ];
  queue.entries = states.flatMap((current, index) => [
    deployEntry(41 + index, {
      state: "deploying",
      runs: [{ name: "Release", jobs: fiveJobs(current) }],
    }),
    deployEntry(51 + index, {
      state: "deploying",
      runs: [{ name: "Release", jobs: fiveJobs({ name, ...current }) }],
    }),
  ]);
  await page.setViewportSize({ width: 375, height: 667 });
  await page.goto("/#deploys");
  for (const number of queue.entries.map(({ number }) => number!)) {
    const row = entryRow(page, number);
    const line = row.locator(".deploy-steps-line");
    const { cutOff } = await inkOf(row.locator(".deploy-step.current"), line);
    expect(cutOff, `${number}`).toBeLessThanOrEqual(0.5);

    const { steps } = await stepsOf(row);
    const drawings = steps.map(({ drawing }) => drawing);
    for (const [index, one] of drawings.entries()) {
      expect(one.width).toBe(one.height);
      expect(one.left).toBeGreaterThanOrEqual(-0.5);
      for (const other of drawings.slice(index + 1))
        expect(
          other.left - one.right > 1 ||
            one.left - other.right > 1 ||
            Math.abs(other.top - one.top) > one.height,
          `the marks of ${number} are apart`,
        ).toBe(true);
    }
  }
  for (const number of [42, 52]) {
    const current = entryRow(page, number).locator(".deploy-step.current");
    const words = current.getByText("awaiting approval: production", {
      exact: true,
    });
    const gate = await rectangleOf(words);
    const above = await rectangleOf(current.locator(".deploy-step-name"));
    expect(gate.top).toBeGreaterThanOrEqual(above.bottom - 1);
    expect(gate.height, "the gate is one line").toBeLessThan(30);
  }
  await expectNoSidewaysScrolling(page);
});

test("where GitHub contradicts the hub or is not read, the row says so and keeps its steps", async ({
  page,
  queue,
}) => {
  queue.entries = [
    deployEntry(41, {
      state: "deploying",
      standing: { kind: "done", at: minutesFromNow(-5) },
      disagrees: true,
      runs: [{ name: "Release", jobs: [{ name: "Ship", state: "succeeded" }] }],
    }),
    deployEntry(42, {
      state: "deploying",
      notRead: { why: "limit", until: minutesFromNow(20) },
      runs: [{ name: "Release", jobs: [{ name: "Ship", state: "running" }] }],
    }),
  ];
  await page.goto("/#deploys");
  await expect(entryRow(page, 41)).toContainText(
    /The hub says deploying · GitHub: all runs succeeded .*\d\d:\d\d/,
  );
  await expect(place(page)).toContainText(
    /GitHub is not read until .*\d\d:\d\d: the hourly limit is nearly used\./,
  );
  await expect(
    entryRow(page, 42).locator(".deploy-step.current"),
  ).toContainText("Ship");
});

test("why no entry is read is said once above the lists, and in a row only what is its own", async ({
  page,
  queue,
}) => {
  const limit = { why: "limit", until: minutesFromNow(20) };
  queue.entries = [
    deployEntry(41, { ...HELD, notRead: limit }),
    deployEntry(42, { notRead: limit }),
    deployEntry(43, { notRead: { why: "refused" } }),
    deployEntry(44),
  ];
  await page.goto("/#deploys");
  const above = place(page).locator(".deploys-not-read");
  await expect(above).toHaveText([/the hourly limit is nearly used\.$/]);
  await expect(place(page).getByText(/hourly limit/)).toHaveCount(1);
  const said = await rectangleOf(above);
  const list = await rectangleOf(page.locator("#deploys-waiting"));
  expect(said.bottom).toBeLessThanOrEqual(list.top);
  await expect(place(page).getByText("GitHub refused")).toHaveCount(1);
  await expect(entryRow(page, 43)).toContainText(
    "GitHub refused the last read.",
  );

  await entryButton(page, 42).click();
  await expect(entrySheet(page)).toContainText("the hourly limit");
  await page.goBack();

  queue.entries = [
    deployEntry(43, { notRead: { why: "refused" } }),
    deployEntry(44),
  ];
  await queue.read();
  await expect(above).toHaveCount(0);
});

test("the jobs of the sheet have one shape, and a run stands apart from the one before", async ({
  page,
  queue,
  isMobile,
}) => {
  const ended = {
    startedAt: minutesFromNow(-9),
    finishedAt: minutesFromNow(-8),
  };
  const url = `${runUrl(7)}/job/1`;
  const jobs = [
    { name: "Build", state: "succeeded", url, ...ended },
    { name: "Test", state: "succeeded", ...ended },
    { name: "Ship", state: "failed", step: "Upload", url, ...ended },
    { name: "Bay ".repeat(30).trim(), state: "succeeded", url, ...ended },
    { name: "Smoke", state: "expected" },
  ];
  queue.entries = [
    deployEntry(41, {
      state: "deploying",
      runs: [
        { url: runUrl(7), name: "Release", jobs },
        { url: runUrl(8), name: "Docs", jobs: jobs.slice(0, 2) },
      ],
    }),
  ];
  if (isMobile) await page.setViewportSize({ width: 375, height: 667 });
  await page.goto("/#deploys/ferry-41");
  const sheet = entrySheet(page);
  await expect(sheet.getByRole("heading", { level: 4 })).toHaveText([
    "Release",
    "Docs",
  ]);
  const runs = sheet.locator(".deploy-read-run");
  const shapes = await runs.first().evaluate((run) =>
    [...run.querySelectorAll("ul > li")].map((job) => {
      const [head, words] = job.children;
      const box = (element: Element) => element.getBoundingClientRect();
      const [name, chip] = head.children;
      return {
        left: box(name).left,
        wordsLeft: words && box(words.children[0]).left,
        height: box(head).height,
        isChipBeside: box(chip).left >= box(name).right,
        areWordsBelow: !words || box(words).top >= box(head).bottom,
        width: box(job).right - box(chip).right,
      };
    }),
  );
  expect(shapes).toHaveLength(jobs.length);
  const [{ left, height }] = shapes;
  for (const [index, shape] of shapes.entries()) {
    const { name, state } = jobs[index];
    expect(shape.left, name).toBeCloseTo(left, 0);
    if (state !== "expected")
      expect(shape.wordsLeft, name).toBeCloseTo(left, 0);
    if (name.length < 10) expect(shape.height, name).toBeCloseTo(height, 0);
    expect(shape.isChipBeside, name).toBe(true);
    expect(shape.areWordsBelow, name).toBe(true);
    expect(shape.width, name).toBeGreaterThanOrEqual(0);
  }
  const before = await rectangleOf(
    runs.first().locator("ul > li").last().locator(".deploy-job-head"),
  );
  const heading = await rectangleOf(runs.nth(1).locator("h4"));
  const betweenJobs = await rectangleOf(runs.nth(1).locator("ul > li").first());
  expect(heading.top - before.bottom).toBeGreaterThan(
    betweenJobs.top - heading.bottom,
  );
  const { width, visibleWidth } = await scrollOf(sheet.locator(".pane-body"));
  expect(width).toBeLessThanOrEqual(visibleWidth);
});

test("the sheet shows the jobs of each run, with the texts of a repository as they are", async ({
  page,
  queue,
}) => {
  const long = "every-island-of-the-bay-".repeat(12);
  const marked = "Ship <img src=x> <b>now</b>";
  queue.entries = [
    deployEntry(41, {
      state: "deploying",
      readAt: minutesFromNow(-3.5),
      ambiguous: true,
      runs: [
        {
          url: runUrl(7),
          name: "Release",
          attachedBy: "commit",
          state: "running",
          stage: "staging",
          jobs: [
            { name: long, state: "succeeded", url: `${runUrl(7)}/job/1` },
            {
              name: marked,
              state: "failed",
              step: "Upload",
              url: `${runUrl(7)}/job/2`,
            },
            { name: "Smoke", state: "expected" },
          ],
        },
        {
          url: "https://github.com.example/harbour",
          name: "Docs",
          attachedBy: "guess",
          jobs: [{ name: "Print", state: "queued" }],
        },
      ],
    }),
  ];
  await page.goto("/#deploys/ferry-41");
  const sheet = entrySheet(page);
  const runs = sheet.locator(".deploy-read-run");
  await expect(runs).toHaveCount(2);
  await expect(
    runs.first().getByRole("link", { name: "Release", exact: true }),
  ).toHaveAttribute("href", runUrl(7));
  await expect(runs.first()).toContainText("matched by the merge commit");
  await expect(runs.first()).not.toContainText("staging");
  await expect(runs.first().getByText(long, { exact: true })).toBeVisible();
  await expect(runs.first().getByText(marked, { exact: true })).toBeVisible();
  await expect(sheet.locator("img")).toHaveCount(0);
  await expect(runs.first()).toContainText("failed at step Upload");
  await expect(
    sheet.getByRole("link", { name: "Open the failed job", exact: true }),
  ).toHaveAttribute("href", `${runUrl(7)}/job/2`);
  await expect(runs.first().locator(".chip")).toHaveText([
    "Succeeded",
    "Failed",
    "Expected",
  ]);

  await expect(runs.nth(1)).toContainText("Docs");
  await expect(runs.nth(1).getByRole("link")).toHaveCount(0);
  await expect(sheet).toContainText("Runs matched by guess:");
  await expect(sheet).toContainText(
    "One of these runs may belong to another deployment.",
  );
  await expect(sheet).toContainText(/Read from GitHub 3\smin\sago\./);
  const { width, visibleWidth } = await scrollOf(sheet.locator(".pane-body"));
  expect(width).toBeLessThanOrEqual(visibleWidth);
});

/* A `gh` that asked GitHub would be told by another cause: it has no login, or the made-up
   repository is refused. */
base("a throwaway board has a stand-in for gh, which fails", async () => {
  const run = new ThrowawayRun("no-github");
  try {
    const board = await startBoard(run, { binary: boardBinary() });
    const at = minutesFromNow(-1);
    const entry = {
      id: `deploy-${DEPLOY_OWNER}-ferry-times-41`,
      url: `https://github.com/${DEPLOY_OWNER}/ferry-times/pull/41`,
      owner: DEPLOY_OWNER,
      repo: "ferry-times",
      number: 41,
      title: "Print the timetable",
      state: "deploying",
      order: 1,
      seq: 1,
      requestedBy: "owner",
      requestedAt: at,
      stateSince: at,
      updatedAt: at,
      signals: [],
      runs: [],
      lines: [],
    };
    await board.restartWithDeployQueue({
      seq: 1,
      hub: null,
      lastHub: null,
      declared: [],
      entries: [entry],
    });
    await expect
      .poll(async () => (await board.request("api/deploys")).entries[0].notRead)
      .toEqual({ why: "failed" });
  } finally {
    await run.end();
  }
});

test("a note is edited in the sheet, counted near its limit, and taken away when blank", async ({
  page,
  queue,
}) => {
  const path = "/api/deploys/ferry-41/note";
  queue.entries = [
    deployEntry(41, {
      note: { text: "after lunch", at: "2026-03-02T09:00:00Z" },
      can: ["note"],
    }),
  ];
  await page.goto("/#deploys/ferry-41");
  const sheet = entrySheet(page);
  const edit = sheet.getByRole("button", { name: "Edit note", exact: true });
  const field = sheet.getByLabel("Note for the hub");
  const count = page.locator("#deploy-entry-note-count");
  const save = sheet.getByRole("button", { name: "Save note", exact: true });

  await edit.click();
  await expect(field).toHaveValue("after lunch");
  await expect(count).toHaveCount(0);
  await field.fill("a".repeat(501));
  await expect(count).toHaveText("501 of 500");
  await expect(save).toBeDisabled();
  await field.fill("a".repeat(500));
  await expect(count).toHaveText("500 of 500");
  await expect(save).toBeEnabled();

  queue.refusal = "The hub has begun the deploy.";
  await field.fill("before noon");
  await save.click();
  await expect(sheet).toContainText(queue.refusal);
  await expect(field).toHaveValue("before noon");
  expect(queue.sent).toEqual([{ path, body: { note: "before noon" } }]);

  queue.refusal = "";
  await expect(save).toBeEnabled();
  await field.fill("  ");
  await save.click();
  await expect(field).toHaveCount(0);
  expect(queue.sent.at(-1)).toEqual({ path, body: { note: null } });
});

test("Escape in the note leaves the field, and only the next one closes the sheet", async ({
  page,
  queue,
}) => {
  queue.entries = [deployEntry(41, { can: ["note"] })];
  await page.goto("/#deploys");
  await entryButton(page, 41).click();
  const sheet = entrySheet(page);
  await sheet.getByRole("button", { name: "Add a note", exact: true }).click();
  const field = sheet.getByLabel("Note for the hub");
  await field.click();
  await page.keyboard.type("before noon");

  await page.keyboard.press("Escape");
  await expect(field).not.toBeFocused();
  await expect(sheet).toBeVisible();
  await expect(field).toHaveValue("before noon");

  await page.keyboard.press("Escape");
  await expect(sheet).toBeHidden();
  await expect(entryButton(page, 41)).toBeFocused();
  expect(queue.sent).toEqual([]);
});

base(
  "the session keys go from the deploys to the first session and to the last",
  async ({ page, sessions }) => {
    const added = [await sessions.add(), await sessions.add()];
    await DeployQueue.of(page);
    await page.goto("/");
    const tabs = page.locator('#tabs .tab:not([id="tab-deploys"])');
    await expect(tabs).toHaveCount(added.length);
    const shown = await tabs.evaluateAll((all) =>
      all.map(({ id }) => id.replace("tab-", "")),
    );
    for (const [key, sid] of [
      ["l", shown[0]],
      ["h", shown[1]],
    ]) {
      await page.goto("/#deploys");
      await expect(place(page)).toBeVisible();
      await page.keyboard.press(key);
      await expect(page, key).toHaveURL(new RegExp(`#${sid}$`));
      await expect(place(page)).toBeHidden();
    }
  },
);

test("on a phone the bar has the title and the way back, and long titles fit", async ({
  page,
  queue,
  isMobile,
  keptSession: { sid },
}) => {
  test.skip(!isMobile, "the desk has a head of its own there");
  const title = `Timetable of ${"every-island-of-the-bay-".repeat(12)}`;
  queue.hub = {
    state: "declared",
    sid,
    title,
    needing: 0,
    canStart: false,
    toAccept: { sid, title },
  };
  queue.entries = [
    deployEntry(41, {
      ...HELD,
      title,
      note: { text: "x".repeat(500), at: "2026-03-02T09:00:00Z" },
      can: ["go_on", "call_off", "note"],
    }),
    deployEntry(42, { title }),
  ];
  queue.offers = [{ ...deployOffer(sid, 45), title }];
  await page.setViewportSize({ width: 375, height: 667 });
  await page.goto("/");
  await page.locator("#tab-deploys").click();
  await expect(page.locator("#bar-name")).toHaveText("Deploys");
  await expect(place(page).locator("h1")).toHaveCount(0);
  await expect(entryButton(page, 41)).toBeVisible();

  const expectNoSidewaysScroll = async (part: string) => {
    const { width, visibleWidth } = await scrollOf(page.locator(part));
    expect(width, part).toBeLessThanOrEqual(visibleWidth);
  };
  for (const part of ["html", "#page-pane", "#deploys-place"])
    await expectNoSidewaysScroll(part);

  await entryButton(page, 41).click();
  await expect(entrySheet(page)).toBeVisible();
  await expectNoSidewaysScroll("#deploy-entry");
  await page.goBack();
  await expect(entrySheet(page)).toBeHidden();

  await expect(backButton(page)).toBeVisible();
  await backToList(page);
  await expect(place(page)).toBeHidden();
});

base(
  "the hub's session has one row that leads to the deploys, and no deploy item",
  async ({ page, sessions }) => {
    const { sid } = await sessions.add({
      items: { "berth-plan": { kind: "action", title: "Check the berths" } },
    });
    await DeployQueue.of(page, (reply) => {
      const session = reply.sessions.find(({ id }) => id === sid);
      const [item] = (session?.items ?? []) as Record<string, unknown>[];
      changeSession(reply, sid, {
        declaredViews: ["deployments"],
        items: [
          item,
          { ...item, id: "ferry-41", kind: "deploy", title: "Timetable 41" },
        ],
      });
    });
    await page.goto(`/#${sid}`);
    await expect(rowOf(page, "berth-plan")).toBeVisible();
    await expect(page.getByText("Timetable 41")).toHaveCount(0);
    await page
      .locator("#hub-deploys")
      .getByRole("button", { name: "Deploys", exact: true })
      .click();
    await expect(page).toHaveURL(/#deploys$/);
    await expect(place(page)).toBeVisible();
  },
);

base(
  "an offer has a chip only where the state of its pull request is known",
  async ({ page, sessions }) => {
    const { sid } = await sessions.add({
      items: { "berth-plan": { kind: "action", title: "Check the berths" } },
    });
    const queue = await DeployQueue.of(page, (reply) => {
      const session = reply.sessions.find(({ id }) => id === sid);
      const [item] = (session?.items ?? []) as Record<string, unknown>[];
      const pull = { ...item, kind: "pr", status: "open" };
      changeSession(reply, sid, {
        items: [
          { ...pull, id: "pr-45", url: pullUrl(45) },
          { ...pull, id: "pr-46", url: pullUrl(46), prState: "approved" },
        ],
      });
    });
    queue.offers = [deployOffer(sid, 45), deployOffer(sid, 46)];
    await page.goto("/#deploys");
    const rows = page.locator("#deploys-offered li");
    await expect(rows).toHaveCount(2);
    await expect(rows.nth(1).locator(".chip")).toHaveText(["Approved"]);
    await expect(rows.nth(0).locator(".chip")).toHaveCount(0);
  },
);
