import assert from "node:assert";
import { afterEach, beforeEach, describe, test, vi } from "vitest";

import type { CustomView } from "../../src/overview-lists.ts";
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

test("the notice of a start stands after the items and before what is finished, also when nothing waits", async () => {
  const { parts, SelectionStore } = await loaded();
  SelectionStore.items.value = [
    { id: "one", kind: "action", status: "done", title: "One" },
  ] as typeof SelectionStore.items.value;
  assert.deepStrictEqual(parts(session("a", { windowNotice: NOTICE })), [
    "items",
    "window-notice/a",
    "done",
  ]);
});

test("a session without a notice has no line, whatever another has", async () => {
  const { parts, readLists } = await loaded();
  assert.strictEqual(
    readLists(session("a", { windowNotice: NOTICE }), null).windowNotice?.text,
    NOTICE,
  );
  assert.deepStrictEqual(parts(session("b")), ["items"]);
});

test("a dismissed notice is gone while the board still has it", async () => {
  const { parts, RowStore } = await loaded();
  RowStore.noticesDismissed.value = { a: true };
  assert.deepStrictEqual(parts(session("a", { windowNotice: NOTICE })), [
    "items",
  ]);
  assert.deepStrictEqual(parts(session("b", { windowNotice: NOTICE })), [
    "items",
    "window-notice/b",
  ]);
});

test("the line stands before the custom views", async () => {
  const { outlineOf, readLists } = await import("../../src/overview-lists.ts");
  const lists = readLists(session("a", { windowNotice: NOTICE }), null);
  const view = {
    key: "a/view/made-up",
    head: { mark: "1" },
    rows: [],
  } as unknown as CustomView;
  assert.deepStrictEqual(
    outlineOf({ ...lists, views: [view] }).map(({ key }) => key),
    ["items", "window-notice/a", "a/view/made-up"],
  );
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
    "../../src/selected-session.ts",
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
    vi.doMock("../../src/selected-session.ts", () => ({}));
    const { dismissWindowNotice } = await import("../../src/board-changes.ts");
    const RowStore = await import("../../src/stores/rows.ts");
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
