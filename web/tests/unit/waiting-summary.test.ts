import assert from "node:assert";
import { afterAll, beforeAll, test, vi } from "vitest";

import { SEPARATOR } from "../../src/marks.ts";
import table from "../fixtures/waiting-summary.json";

/* The host makes its waiting summary by the same case file: a change of the page's count, groups,
   order or words changes that file, and the host's rule with it. */

const MOCKED = [
  "preact",
  "../../src/needs-you.ts",
  "../../src/place.ts",
  "../../src/redraw.ts",
  "../../src/sheet-place.ts",
  "../../src/terminal.ts",
  "../../src/view-details.ts",
];

type Listed = {
  group: string;
  place: number;
  title: string;
  count: number;
  state: string;
};

let listed: Map<string, Listed>;
let total: number;

/* The board of the case file, read by the page as it reads the host's. */
beforeAll(async () => {
  vi.useFakeTimers({ now: Date.parse(table.now), toFake: ["Date"] });
  const board = {
    sessions: table.cases.flatMap(({ session }) => session ?? []),
    unreadable: table.cases.flatMap(({ unreadable }) => unreadable ?? []),
  };
  vi.stubGlobal("fetch", (path: string) =>
    Promise.resolve(
      new Response(JSON.stringify(path.startsWith("api/board") ? board : {})),
    ),
  );
  vi.stubGlobal("HTMLElement", class {});
  vi.stubGlobal("document", {
    visibilityState: "visible",
    activeElement: null,
    getElementById: () => null,
    querySelector: () => null,
    querySelectorAll: () => [],
    addEventListener: () => {},
  });
  vi.stubGlobal("history", {
    state: null,
    pushState: () => {},
    replaceState: () => {},
    go: () => {},
  });
  vi.stubGlobal("location", { hash: "", pathname: "/" });
  vi.stubGlobal("window", {
    localStorage: { getItem: () => null, setItem() {}, removeItem() {} },
    addEventListener: () => {},
  });
  vi.stubGlobal("matchMedia", () => ({
    matches: false,
    addEventListener() {},
  }));
  vi.doMock("preact", async (original) => ({
    ...(await original<typeof import("preact")>()),
    render: () => {},
  }));
  vi.doMock("../../src/needs-you.ts", () => ({
    showNeedsYouCount: () => {},
    hideNeedsYouCount: () => {},
  }));
  vi.doMock("../../src/place.ts", () => ({
    keepPlace: (change: () => void) => change(),
    openRows: () => [],
  }));
  vi.doMock("../../src/redraw.ts", () => ({
    redraw: () => {},
    requestRedraw: () => {},
  }));
  vi.doMock("../../src/sheet-place.ts", () => ({ placeSheet: () => {} }));
  vi.doMock("../../src/terminal.ts", () => ({
    handOverTerminal: () => {},
    resumeTerminal: () => {},
    showTerminalState: () => {},
    terminalConnection: () => null,
  }));
  vi.doMock("../../src/view-details.ts", () => ({
    reviewDetails: () => {},
    askForDetails: () => {},
  }));

  const { refresh } = await import("../../src/board-reading.ts");
  const { needsYouCount, sessionRows, waitingCount } =
    await import("../../src/sessions.ts");
  const { displayedTitle } =
    await import("../../src/rules/notification-rules.ts");
  await refresh();

  const places = new Map<string, number>();
  listed = new Map(
    sessionRows().map(({ session, group, words }) => {
      const place = (places.get(group) ?? 0) + 1;
      places.set(group, place);
      const row = {
        group,
        place,
        title: displayedTitle(session),
        count: waitingCount(session).count,
        state: words.join(SEPARATOR),
      };
      return [session.id, row];
    }),
  );
  total = needsYouCount();
});

afterAll(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
  for (const module of MOCKED) vi.doUnmock(module);
});

for (const { name, session, unreadable, expected } of table.cases)
  test(name, () => {
    const { id } = (session ?? unreadable)!;
    assert.deepStrictEqual(listed.get(id) ?? null, expected);
  });

test("the total is the sum of the counts", () => {
  assert.strictEqual(total, table.total);
});

test("every session listed is that of a case", () => {
  const expected = table.cases.filter((each) => each.expected !== null);
  assert.strictEqual(listed.size, expected.length);
});
