import fs from "node:fs";
import path from "node:path";

import type { Page } from "@playwright/test";

import { KEEP_PAGE } from "../../src/rules/page-build.ts";
import { openPlan } from "./initiative";
import { expectKept, openAgain, openFirst } from "./kept-page";
import { boardRead, closeSheet, openItem, openedSheet, poll } from "./overview";
import { Resources } from "./support/resources";
import {
  expectBuild,
  type BuildFile,
  type StandInHost,
} from "./support/stand-in-host";
import { expect, testOnStandInHost as test } from "./support/test";
import { leaveAndReturn, setHidden } from "./support/visibility";

const OLDER_WORKER = path.resolve(
  import.meta.dirname,
  "../fixtures/service-worker-without-kept-page.js",
);

/* What is held here is the same at every size. */
const ANY_SIZE = { tag: "@any-size" };

/** Lets the page read the board once more, which is its next chance for a reload. */
async function nextRead(page: Page): Promise<void> {
  const read = boardRead(page);
  await poll(page);
  await (await read).finished();
}

/** Does `act` and waits until the page was told which page build the host serves. */
async function comparedAfter(
  page: Page,
  act: () => Promise<void>,
): Promise<void> {
  const compared = page.waitForResponse(
    (response) =>
      new URL(response.url()).pathname === "/" &&
      !response.request().isNavigationRequest(),
  );
  await act();
  await (await compared).finished();
}

const returnAndCompare = (page: Page) =>
  comparedAfter(page, () => leaveAndReturn(page));

/**
 * Waits until the worker has answered every keep the page asked for so far. It takes them in turn, so
 * one more is answered last. The device has the page build some time before the page is told.
 */
async function keepsAnswered(page: Page): Promise<void> {
  await page.evaluate(
    (type) =>
      new Promise<void>((resolve) => {
        const { port1, port2 } = new MessageChannel();
        port1.onmessage = ({ data }) => {
          if ("result" in data) resolve();
        };
        navigator.serviceWorker.controller!.postMessage({ type }, [port2]);
      }),
    KEEP_PAGE,
  );
}

test(
  "a request below api/ of a page the worker controls reaches the routes of the test",
  ANY_SIZE,
  async ({ context }) => {
    const { page } = await openFirst(context);
    await page.route("**/api/push", (route) =>
      route.fulfill({ json: { stubbed: true } }),
    );

    const answers = await page.evaluate(async () => {
      const read = await fetch("./api/push");
      const written = await fetch("./api/push", { method: "POST", body: "{}" });
      return [await read.json(), await written.json()];
    });

    expect(answers).toEqual([{ stubbed: true }, { stubbed: true }]);
  },
);

test.describe("an update of the host", () => {
  test("shows at the next open", ANY_SIZE, async ({ context, host }) => {
    await (await openFirst(context)).page.close();
    host.serve("second");

    const { page, loads } = await openAgain(context);

    await expectBuild(page, "second");
    await expectKept(page, "second");
    expect(loads()).toBe(1);
  });

  test("shows at one reload", ANY_SIZE, async ({ context, host }) => {
    const { page, loads } = await openFirst(context);
    host.serve("second");

    await page.reload();

    await expectBuild(page, "second");
    await expectKept(page, "second");
    expect(loads()).toBe(2);
  });

  test(
    "shows in a page left open once the user returns to it, after one reload",
    ANY_SIZE,
    async ({ context, host }) => {
      const { page, loads } = await openFirst(context);
      host.serve("second");
      await nextRead(page);
      await expectBuild(page, "first");

      await setHidden(page, true);
      await nextRead(page);
      await expectBuild(page, "first");
      await setHidden(page, false);

      await expectBuild(page, "second");
      await returnAndCompare(page);
      await nextRead(page);
      await expectBuild(page, "second");
      expect(loads()).toBe(2);
    },
  );

  test(
    "shows by itself where the host was too slow and the old page came first",
    ANY_SIZE,
    async ({ context, host }) => {
      await (await openFirst(context)).page.close();
      host.serve("second");
      const answer = host.hold(/^\/$/);

      const { page, loads } = await openAgain(context);
      await expectBuild(page, "first");
      answer();

      await expectBuild(page, "second");
      await expectKept(page, "second");
      expect(loads()).toBe(2);
    },
  );

  test(
    "shows by itself in a page that stays open and in sight over the restart",
    ANY_SIZE,
    async ({ context, host }) => {
      const { page, loads } = await openFirst(context);
      host.stop();
      await poll(page);
      await expect(page.locator("#note")).toContainText("not running");
      host.serve("second");
      host.start();
      await poll(page);

      await expectBuild(page, "second");
      await expect(page.locator("#note")).toBeEmpty();
      expect(loads()).toBe(2);
    },
  );

  test(
    "shows within about a minute in a page in sight that never saw its host away",
    ANY_SIZE,
    async ({ context, host }) => {
      const { page, loads } = await openFirst(context);
      host.serve("second");
      await nextRead(page);
      await expectBuild(page, "first");
      await expect(page.locator("#note")).toBeEmpty();

      await page.clock.fastForward("01:00");

      await expectBuild(page, "second");
      await expectKept(page, "second");
      await comparedAfter(page, () => page.clock.fastForward("01:00"));
      await nextRead(page);
      await expectBuild(page, "second");
      expect(loads()).toBe(2);
    },
  );

  test(
    "shows in a page that was closed over the restart",
    ANY_SIZE,
    async ({ context, host }) => {
      await (await openFirst(context)).page.close();
      host.stop();
      const { page: away } = await openAgain(context);
      await expectBuild(away, "first");
      await away.close();
      host.serve("second");
      host.start();

      const { page, loads } = await openAgain(context);

      await expectBuild(page, "second");
      expect(loads()).toBe(1);
    },
  );

  test(
    "shows each time, also back to a page build from before",
    ANY_SIZE,
    async ({ context, host }) => {
      const { page, loads } = await openFirst(context);
      for (const build of ["second", "first", "second", "first"]) {
        host.serve(build);
        await leaveAndReturn(page);
        await expectBuild(page, build);
        await expectKept(page, build);
      }
      expect(loads()).toBe(5);

      host.stop();
      const { page: away } = await openAgain(context);
      await expectBuild(away, "first");
    },
  );

  test(
    "reloads a page once, also where that brought the old page again",
    ANY_SIZE,
    async ({ context, host }) => {
      const { page, loads } = await openFirst(context);
      host.serve("second", { opened: "first" });
      await leaveAndReturn(page);
      await expect.poll(loads).toBe(2);
      await expectBuild(page, "first");

      for (let round = 0; round < 3; round++) {
        await returnAndCompare(page);
        await nextRead(page);
      }

      await expectBuild(page, "first");
      expect(loads()).toBe(2);
    },
  );
});

const BROKEN: { what: string; file: BuildFile; damage: "lack" | "breakOff" }[] =
  [
    { what: "without its script", file: "script", damage: "lack" },
    { what: "without its stylesheet", file: "stylesheet", damage: "lack" },
    { what: "whose script breaks off", file: "script", damage: "breakOff" },
    {
      what: "whose stylesheet breaks off",
      file: "stylesheet",
      damage: "breakOff",
    },
  ];

for (const { what, file, damage } of BROKEN)
  test(
    `a page build ${what} never takes the place of the kept page`,
    ANY_SIZE,
    async ({ context, host }) => {
      const { page, loads } = await openFirst(context);
      host.serve("second");
      host[damage](file);
      await leaveAndReturn(page);
      await expect.poll(() => host.faultsMet).toBeGreaterThan(0);
      await nextRead(page);
      await expectKept(page, "first");
      await expectBuild(page, "first");
      expect(loads()).toBe(1);

      host.stop();
      const { page: away } = await openAgain(context);
      await expectBuild(away, "first");
      await expectKept(away, "first");
      await away.close();

      host.mend();
      host.start();
      await leaveAndReturn(page);
      await expectBuild(page, "second");
      await expectKept(page, "second");
      expect(loads()).toBe(2);
    },
  );

test.describe("a draft", () => {
  /** Types an answer to the loan period and leaves it unsaved in its closed sheet. */
  async function leaveDraft(page: Page, sid: string): Promise<void> {
    await page.goto(`/#${sid}`);
    const sheet = await openItem(page, "loan-period");
    await sheet
      .getByRole("textbox", { name: "Your answer" })
      .fill("Five weeks");
    await closeSheet(page);
  }

  /** Has the host serve another page build, which the page keeps and does not reload for. */
  async function expectHeldBack(page: Page, host: StandInHost): Promise<void> {
    host.serve("second");

    await leaveAndReturn(page);
    await expectKept(page, "second");
    await keepsAnswered(page);
    await nextRead(page);
    await nextRead(page);

    /* The window notes a reload before it asks for it, and the old page stays in sight until the new
       one arrives. */
    const noted = await page.evaluate(() => Object.keys(sessionStorage));
    expect(noted, "no reload is on its way").toEqual([]);
    await expectBuild(page, "first");
    const sheet = await openItem(page, "loan-period");
    await expect(
      sheet.getByRole("textbox", { name: "Your answer" }),
    ).toHaveValue("Five weeks");
  }

  async function draftOverUpdate(
    page: Page,
    host: StandInHost,
    sid: string,
  ): Promise<void> {
    await leaveDraft(page, sid);
    await expectHeldBack(page, host);
  }

  /** Answers the item in a page of another device. */
  async function answerElsewhere(
    other: Page,
    sid: string,
    item: string,
  ): Promise<void> {
    await other.goto(`/#${sid}`);
    const sheet = await openItem(other, item);
    await sheet.getByRole("textbox", { name: "Your answer" }).fill("Six weeks");
    const saved = other.waitForResponse(/\/user$/);
    await sheet.getByRole("button", { name: "Save answer" }).click();
    expect((await saved).ok()).toBe(true);
  }

  const ITEMS = {
    "loan-period": { kind: "decision", title: "How long is a loan?" },
    "reminder-time": { kind: "decision", title: "When is a reminder sent?" },
  };

  test(
    "holds the new page back until it is sent",
    ANY_SIZE,
    async ({ context, host, sessions }) => {
      const { sid } = await sessions.add({ items: ITEMS });
      const { page, loads } = await openFirst(context);
      await draftOverUpdate(page, host, sid);
      expect(loads()).toBe(1);

      await openedSheet(page)
        .getByRole("button", { name: "Save answer" })
        .click();
      await expect(openedSheet(page)).toBeHidden();
      await poll(page);

      await expectBuild(page, "second");
      await page.locator("#finished-items-toggle").click();
      await openItem(page, "loan-period");
      await expect(openedSheet(page)).toContainText("Five weeks");
      expect(loads()).toBe(2);
    },
  );

  test(
    "holds the new page back until it is cleared",
    ANY_SIZE,
    async ({ context, host, sessions }) => {
      const { sid } = await sessions.add({ items: ITEMS });
      const { page, loads } = await openFirst(context);
      await draftOverUpdate(page, host, sid);
      expect(loads()).toBe(1);

      await openedSheet(page)
        .getByRole("textbox", { name: "Your answer" })
        .fill("");
      await closeSheet(page);
      await poll(page);

      await expectBuild(page, "second");
      expect(loads()).toBe(2);
    },
  );

  test(
    "lets the new page in once its item was answered on another device, after one reload",
    ANY_SIZE,
    async ({ context, host, sessions, openPage }) => {
      const { sid } = await sessions.add({ items: ITEMS });
      const { page, loads } = await openFirst(context);
      await leaveDraft(page, sid);
      await answerElsewhere(await openPage({}), sid, "loan-period");
      await nextRead(page);
      host.serve("second");

      await leaveAndReturn(page);

      await expectBuild(page, "second");
      await returnAndCompare(page);
      await nextRead(page);
      await expectBuild(page, "second");
      expect(loads()).toBe(2);
    },
  );

  test(
    "holds the new page back while only another item was answered on another device",
    ANY_SIZE,
    async ({ context, host, sessions, openPage }) => {
      const { sid } = await sessions.add({ items: ITEMS });
      const { page, loads } = await openFirst(context);
      await leaveDraft(page, sid);
      await answerElsewhere(await openPage({}), sid, "reminder-time");
      await nextRead(page);

      await expectHeldBack(page, host);

      expect(loads()).toBe(1);
    },
  );
});

test(
  "a host that goes back to a worker without the kept page shows its own page, and the device's never again",
  ANY_SIZE,
  async ({ context, host }) => {
    const { page } = await openFirst(context);
    await page.addInitScript(() => {
      navigator.serviceWorker.addEventListener("controllerchange", () => {
        document.documentElement.dataset.workerChanged = "";
      });
    });
    host.serve("older");
    host.serveWorker(fs.readFileSync(OLDER_WORKER, "utf8"));

    await page.reload();
    await expectBuild(page, "older");
    await expect(page.locator("html")).toHaveAttribute("data-worker-changed");

    host.serve("oldest");
    await page.reload();
    await expectBuild(page, "oldest");
    host.stop();
    await expect(page.reload()).rejects.toThrow(/net::/);
  },
);

test(
  "a window left open follows a host that goes back to a worker without the kept page, after one reload",
  ANY_SIZE,
  async ({ context, host }) => {
    const { page, loads } = await openFirst(context);
    const { page: other } = await openAgain(context);
    await expectBuild(other, "first");
    await page.evaluate(() => {
      navigator.serviceWorker.addEventListener("controllerchange", () => {
        document.documentElement.dataset.workerChanged = "";
      });
    });
    host.serve("older");
    host.serveWorker(fs.readFileSync(OLDER_WORKER, "utf8"));

    await other.reload();
    await expectBuild(other, "older");
    await expect(page.locator("html")).toHaveAttribute("data-worker-changed");
    await expectBuild(page, "first");
    expect(loads()).toBe(1);

    await returnAndCompare(page);
    /* The page's wait for the worker begins some time after the comparison. */
    await expect
      .poll(async () => {
        await page.clock.runFor(5000);
        return loads();
      })
      .toBe(2);
    await expectBuild(page, "older");

    for (let round = 0; round < 3; round++) await returnAndCompare(page);
    await expectBuild(page, "older");
    expect(loads()).toBe(2);
  },
);

test(
  "nothing below api/ is kept or answered by the device, and the kept board is the board's own text",
  ANY_SIZE,
  async ({ context, host, sessions }) => {
    const { sid } = await sessions.add({
      items: {
        "loan-period": { kind: "decision", title: "How long is a loan?" },
      },
      initiative: {
        name: "card-catalogue",
        phases: [
          {
            title: "Card index",
            status: "in_progress",
            tasks: [{ id: 1, title: "Add the index", status: "in_progress" }],
          },
        ],
      },
    });
    /* A route that goes on answering without the host would be taken for the device. */
    await Resources.answerWithHost(context);
    const { page } = await openFirst(context);
    const asked = new Set<string>();
    const boards: string[] = [];
    page.on("request", (request) => {
      const { pathname, search } = new URL(request.url());
      if (pathname.startsWith("/api/"))
        asked.add(`${request.method()} ${pathname}${search}`);
    });
    page.on("response", async (response) => {
      if (new URL(response.url()).pathname === "/api/board")
        boards.push(await response.text().catch(() => ""));
    });
    await openPlan(page, sid);
    await page.goto(`/#${sid}/items`);
    await page.reload();
    const sheet = await openItem(page, "loan-period");
    await sheet
      .getByRole("textbox", { name: "Your answer" })
      .fill("Five weeks");
    await sheet.getByRole("button", { name: "Save answer" }).click();
    await expect(sheet).toBeHidden();
    await nextRead(page);
    await setHidden(page, true);

    const held = await page.evaluate(async () => {
      const cached = await Promise.all(
        (await caches.keys()).map(async (name) =>
          (await (await caches.open(name)).keys()).map(({ url }) => url),
        ),
      );
      return {
        cached: cached.flat().map((url) => new URL(url).pathname),
        stored: { ...localStorage } as Record<string, string>,
        ofWindow: Object.keys(sessionStorage),
        databases: (await indexedDB.databases()).map(({ name }) => name),
      };
    });
    expect([...asked]).toEqual(
      expect.arrayContaining([
        "GET /api/board",
        "GET /api/machine",
        "GET /api/session-controls",
        `GET /api/sessions/${sid}/initiative`,
        `POST /api/sessions/${sid}/items/loan-period/user`,
      ]),
    );
    expect(held.cached).toContain("/");
    expect(held.cached.filter((path) => path.startsWith("/api"))).toEqual([]);

    const kept = JSON.parse(held.stored["agent-board.kept-board./"]!);
    expect(Object.keys(kept).sort()).toEqual(["readAt", "text"]);
    expect(typeof kept.readAt).toBe("number");
    expect(boards).toContain(kept.text);
    expect(kept.text).toContain("Five weeks");
    expect(Object.keys(held.stored).sort()).toEqual([
      "agent-board.carried-over",
      "agent-board.kept-board./",
    ]);
    expect(held.ofWindow).toEqual([]);
    expect(held.databases).toEqual([]);

    host.stop();
    const answers = await page.evaluate(
      (addresses) =>
        Promise.all(
          addresses.map((address) =>
            fetch(address).then(
              () => `${address} was answered`,
              () => "failed",
            ),
          ),
        ),
      [...asked].map((request) => request.split(" ")[1]!),
    );
    expect(new Set(answers)).toEqual(new Set(["failed"]));
  },
);
