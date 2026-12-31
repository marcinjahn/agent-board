/* What a redraw does with the terminal while the page has only the kept board. */

import assert from "node:assert";
import { afterEach, beforeEach, test, vi } from "vitest";

import type { Session } from "../../src/payloads.ts";

const nothing = () => {};
const later = () => nothing;

/* All that draws, measures or asks. */
const DRAWING: Record<string, Record<string, unknown>> = {
  "../../src/board-changes.ts": { dropCopyAdvice: nothing },
  "../../src/components/opened-row.tsx": {},
  "../../src/components/page-states.tsx": { readPageState: () => null },
  "../../src/components/session-header.tsx": {
    readHeader: () => ({ content: null }),
  },
  "../../src/components/tracked-row.ts": {},
  "../../src/cursor.ts": { markCursor: nothing },
  "../../src/end-session.ts": { drawEndControl: later },
  "../../src/needs-you.ts": { nameWindow: nothing },
  "../../src/opened-row.ts": { closeLostRow: later },
  "../../src/overview-lists.ts": { readLists: () => null },
  "../../src/page.tsx": {
    drawBar: nothing,
    drawOverview: nothing,
    drawPage: nothing,
    drawParts: nothing,
    drawTogether: (gather: () => unknown) => gather(),
    listScroll: () => 0,
    measureBar: nothing,
    rememberPaneFocus: later,
    settleSessionList: nothing,
  },
  "../../src/place.ts": {
    measureFoot: nothing,
    noteRedraw: nothing,
    settleAfter: (change: () => void) => change(),
  },
  "../../src/report-bodies.ts": { followOpenedReport: nothing },
  "../../src/selected-session.ts": { leaveLostPlace: nothing },
  "../../src/sheet-place.ts": { placeSheet: nothing },
  "../../src/step-work.ts": { followOpenedStep: nothing },
  "../../src/view-details.ts": { askForDetails: nothing },
};
const CONTROL_VIEW = "../../src/control-view.ts";

beforeEach(() => vi.resetModules());
afterEach(() => {
  vi.unstubAllGlobals();
  for (const module of [...Object.keys(DRAWING), CONTROL_VIEW])
    vi.doUnmock(module);
});

const SESSION: Session = {
  id: "a",
  needsYou: 0,
  live: true,
  controllable: true,
  items: [],
};

test("the terminal of the session on screen is opened by the first read, not on the kept board", async () => {
  vi.stubGlobal("HTMLElement", class {});
  vi.stubGlobal("document", { hidden: false, activeElement: null });
  vi.stubGlobal("window", {
    localStorage: { getItem: () => null, setItem() {}, removeItem() {} },
  });
  vi.stubGlobal("matchMedia", () => ({ matches: false }));
  const opened: (string | null)[] = [];
  for (const [module, exports] of Object.entries(DRAWING))
    vi.doMock(module, () => exports);
  vi.doMock(CONTROL_VIEW, () => ({
    applyControlParts: nothing,
    drawControlOf: nothing,
    drawSideBySide: () => false,
    fitColumns: () => false,
    rescaleTerminalSoon: nothing,
    showControl: (session: Session | null) =>
      void opened.push(session?.id ?? null),
    showImageButton: nothing,
  }));
  const BoardStore = await import("../../src/stores/board.ts");
  const LayoutStore = await import("../../src/stores/layout.ts");
  const SelectionStore = await import("../../src/stores/selection.ts");
  const { redraw } = await import("../../src/redraw.ts");
  LayoutStore.arrangement.value = "desk";
  BoardStore.sessions.value = [SESSION];
  SelectionStore.sid.value = SESSION.id;
  SelectionStore.place.value = "control";

  BoardStore.phase.value = "kept";
  redraw();
  assert.deepStrictEqual(opened, [null]);
  /* The room of the terminal is there already, so that nothing jumps at the read. */
  assert.strictEqual(LayoutStore.shown.value.control, true);

  BoardStore.phase.value = "ready";
  redraw();
  assert.deepStrictEqual(opened, [null, SESSION.id]);
});
