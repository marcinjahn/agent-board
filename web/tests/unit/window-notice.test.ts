import assert from "node:assert";
import { afterEach, beforeEach, describe, test, vi } from "vitest";

import type { ListedSession } from "../../src/sessions.ts";

beforeEach(() => vi.resetModules());

const NOTICE = "This session has no monitors.";
const session = (
  id: string,
  more: Partial<ListedSession> = {},
): ListedSession => ({
  id,
  live: true,
  ...more,
});

async function loaded() {
  const { outlineOf, readLists } = await import("../../src/overview-lists.ts");
  const RowStore = await import("../../src/stores/rows.ts");
  const SelectionStore = await import("../../src/stores/selection.ts");
  const parts = (of: ListedSession) =>
    outlineOf(readLists(of, null)).map(({ key }) => key);
  return { parts, readLists, RowStore, SelectionStore };
}

test("the notice of a start stands below what needs the user and above what waits on others", async () => {
  const { parts, SelectionStore } = await loaded();
  SelectionStore.items.value = [
    { id: "one", kind: "action", status: "done", title: "One" },
    { id: "two", kind: "waiting", status: "open", title: "Two" },
    { id: "three", kind: "action", status: "open", title: "Three" },
  ] as typeof SelectionStore.items.value;
  assert.deepStrictEqual(parts(session("a", { windowNotice: NOTICE })), [
    "needs",
    "window-notice/a",
    "waiting",
    "finished-items",
  ]);
});

test("a session without a notice has no line, whatever another has", async () => {
  const { parts, readLists } = await loaded();
  assert.deepStrictEqual(
    readLists(session("a", { windowNotice: NOTICE }), null).parts.map((part) =>
      part.kind === "notice" ? part.notice.text : part.key,
    ),
    [NOTICE],
  );
  assert.deepStrictEqual(parts(session("b")), []);
});

test("a dismissed notice is gone while the board still has it", async () => {
  const { parts, RowStore } = await loaded();
  RowStore.noticesDismissed.value = { a: true };
  assert.deepStrictEqual(parts(session("a", { windowNotice: NOTICE })), []);
  assert.deepStrictEqual(parts(session("b", { windowNotice: NOTICE })), [
    "window-notice/b",
  ]);
});

describe("dismissing", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
    for (const module of MOCKED) vi.doUnmock(module);
  });

  const MOCKED = [
    "../../src/page.tsx",
    "../../src/redraw.ts",
    "../../src/place.ts",
    "../../src/board-reading.ts",
    "../../src/end-session.ts",
    "../../src/selected-session.ts",
    "../../src/opened-row.ts",
    "../../src/components/opened-row.tsx",
  ];

  /* The dismissal on a server that answers with `status`. */
  async function dismissed(status: number) {
    const requests: unknown[][] = [];
    const notes: string[] = [];
    vi.stubGlobal(
      "fetch",
      async (path: string, { method, body }: RequestInit) => {
        requests.push([method, path, JSON.parse(String(body))]);
        return new Response("{}", { status });
      },
    );
    vi.doMock("../../src/page.tsx", () => ({
      setNote: (text: string) => notes.push(text),
      drawRowValues: () => {},
    }));
    vi.doMock("../../src/redraw.ts", () => ({
      redraw: () => {},
      requestRedraw: () => {},
    }));
    vi.doMock("../../src/place.ts", () => ({
      keepPlace: (change: () => void) => change(),
    }));
    vi.doMock("../../src/board-reading.ts", () => ({
      refresh: async (settle?: () => void) => settle?.(),
    }));
    vi.doMock("../../src/end-session.ts", () => ({}));
    vi.doMock("../../src/selected-session.ts", () => ({}));
    vi.doMock("../../src/opened-row.ts", () => ({}));
    vi.doMock("../../src/components/opened-row.tsx", () => ({}));
    const { dismissWindowNotice } = await import("../../src/board-changes.ts");
    const RowStore = await import("../../src/stores/rows.ts");
    const BoardStore = await import("../../src/stores/board.ts");
    BoardStore.phase.value = "ready";
    dismissWindowNotice("a");
    const atOnce = { ...RowStore.noticesDismissed.value };
    await new Promise((resolve) => setTimeout(resolve));
    return {
      atOnce,
      after: { ...RowStore.noticesDismissed.value },
      requests,
      notes,
    };
  }

  test("takes the line away at once and tells the server", async () => {
    const { atOnce, after, requests, notes } = await dismissed(200);
    assert.deepStrictEqual(atOnce, { a: true });
    assert.deepStrictEqual(requests, [
      ["POST", "api/sessions/a/window-notice", { dismissed: true }],
    ]);
    assert.deepStrictEqual(after, {});
    assert.deepStrictEqual(notes, [""]);
  });

  test("brings the line back with a message when it was not saved", async () => {
    const { atOnce, after, notes } = await dismissed(500);
    assert.deepStrictEqual(atOnce, { a: true });
    assert.deepStrictEqual(after, {});
    assert.deepStrictEqual(notes, ["That change was not saved. Try again."]);
  });
});
