import assert from "node:assert";
import { afterEach, beforeEach, test, vi } from "vitest";

import type { ListsSnapshot } from "../../src/decisions-lists.ts";
import type { Place } from "../../src/place.ts";

const MOCKED = [
  "../../src/page.tsx",
  "../../src/frame.ts",
  "../../src/components/tracked-row.ts",
];

beforeEach(() => vi.resetModules());

afterEach(() => {
  vi.unstubAllGlobals();
  for (const module of MOCKED) vi.doUnmock(module);
});

/* A column scrolled to `from`, which can be scrolled to `end` once the change is made, with a
   header whose top is at 500. `grown` is how far down the change and the browser leave it. */
async function underHeader({ from, end, grown }: { from: number; end: number; grown: number }) {
  let top = 500;
  const column = {
    scrollTop: from,
    getBoundingClientRect: () => ({ top: 0, bottom: 800 }),
    scrollBy({ top: by }: { top: number }) {
      const to = Math.min(Math.max(column.scrollTop + by, 0), end);
      top -= to - column.scrollTop;
      column.scrollTop = to;
    },
  };
  const header = { id: "made-up/fold", getBoundingClientRect: () => ({ top }) };
  const drawn: Place[] = [];
  vi.doMock("../../src/page.tsx", () => ({
    mainScroll: () => column,
    barBottom: () => 0,
    drawPlace: (place: Place) => drawn.push(place),
  }));
  vi.doMock("../../src/frame.ts", () => ({ drawnAs: () => true, barStands: () => false }));
  vi.doMock("../../src/components/tracked-row.ts", () => ({ rowElement: () => null }));
  vi.stubGlobal("document", { getElementById: () => header });
  const { keepPlace, settlePlace } = await import("../../src/place.ts");
  const DrawingStore = await import("../../src/stores/drawing.ts");
  const { readLists } = await import("../../src/decisions-lists.ts");
  DrawingStore.lists.value = readLists({ id: "a", live: true }, null) as ListsSnapshot;
  const change = () => {
    /* The browser keeps the scroll within the page. */
    const within = Math.min(column.scrollTop, end);
    top += grown + column.scrollTop - within;
    column.scrollTop = within;
  };
  keepPlace(change, header as unknown as Element);
  settlePlace(drawn[0]);
  return { header: top, scroll: column.scrollTop };
}

test("a pressed header is scrolled back to where it was", async () => {
  assert.deepStrictEqual(await underHeader({ from: 300, end: 900, grown: -70 }), {
    header: 500,
    scroll: 230,
  });
});

test("a pressed header moves down by what the page has become too short to be scrolled", async () => {
  assert.deepStrictEqual(await underHeader({ from: 300, end: 260, grown: 0 }), {
    header: 540,
    scroll: 260,
  });
});
