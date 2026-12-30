/* How a custom view starts, what the user's own choice makes of it, and when its detail is asked
   for. */

import assert from "node:assert";
import type { VNode } from "preact";
import { afterEach, beforeEach, test, vi } from "vitest";

import { changeFold, readStoredFolds } from "../../src/folds.ts";
import type { Session } from "../../src/payloads.ts";
import type { Arrangement } from "../../src/rules/page-layout.ts";
import type { Place } from "../../src/rules/places.ts";
import { selectSession } from "../../src/selected-session.ts";
import { getJson } from "../../src/server.ts";
import * as BoardStore from "../../src/stores/board.ts";
import * as DrawingStore from "../../src/stores/drawing.ts";
import * as LayoutStore from "../../src/stores/layout.ts";
import * as SelectionStore from "../../src/stores/selection.ts";
import { askForDetails } from "../../src/view-details.ts";
import { framedView } from "../../src/view-frames.ts";
import initiative from "../../src/views/initiative.ts";
import { register } from "../../src/views.ts";
import type { ViewModule } from "../../src/views.ts";

vi.mock("../../src/page.tsx", () => ({ drawRowValues: () => {} }));
vi.mock("../../src/place.ts", () => ({ keepPlace: () => {} }));
vi.mock("../../src/redraw.ts", () => ({
  redraw: () => {},
  requestRedraw: () => {},
}));
vi.mock("../../src/server.ts", () => ({
  getJson: vi.fn(() => new Promise(() => {})),
  startingName: () => null,
}));
vi.mock("../../src/terminal.ts", () => ({}));

const ARRANGEMENTS: Arrangement[] = ["phone", "desk"];
const STORED = "agent-board.initiative-folds";

/* A view that starts folded, with a group that starts open. */
const other: ViewModule = {
  name: "other",
  folds: "agent-board.other-folds",
  startsFolded: true,
  summary: () => ({}),
  model: (_summary, _detail, folds) => ({
    title: "Other",
    count: 1,
    empty: "",
    rows: [
      {
        key: "group",
        rowMark: "group",
        foldable: true,
        open: folds.open("group", true),
        defaultOpen: true,
      },
    ],
  }),
  draw: () => null as unknown as VNode,
};

const plan: ViewModule = initiative;

register(plan);
register(other);

const SESSION: Session = {
  id: "s",
  needsYou: 0,
  live: true,
  controllable: false,
  items: [],
  views: ["initiative"],
  initiative: {
    slug: "made-up",
    stamp: "1",
    total: 3,
    counts: { in_progress: 1, pending: 1, completed: 1 },
    current: null,
    currentCount: 0,
    problem: null,
  },
};

/* Two phases with a task each, the first of them in progress, and a completed one. */
const PLAN = {
  slug: "made-up",
  stamp: "1",
  phases: [
    { id: "1", status: "in_progress", tasks: [{ id: "1" }] },
    { id: "2", status: "pending", tasks: [{ id: "1" }] },
    { id: "3", status: "completed" },
  ],
};

let storage: Map<string, string>;

beforeEach(() => {
  storage = new Map();
  vi.stubGlobal("window", {
    localStorage: {
      getItem: (key: string) => storage.get(key) ?? null,
      setItem: (key: string, value: string) => storage.set(key, value),
      removeItem: (key: string) => storage.delete(key),
    },
  });
  vi.stubGlobal("document", { hidden: false });
  vi.mocked(getJson).mockClear();
  BoardStore.phase.value = "loading";
  BoardStore.sessions.value = [SESSION];
  BoardStore.detailRequest.value = null;
  BoardStore.details.value = {};
  SelectionStore.sid.value = SESSION.id;
  SelectionStore.place.value = "initiative";
  DrawingStore.lists.value = {} as typeof DrawingStore.lists.value;
  readStoredFolds();
});

afterEach(() => vi.unstubAllGlobals());

function holdPlan(): void {
  BoardStore.details.value = {
    "s/view/initiative": { sid: "s", view: plan, askedFor: "1", detail: PLAN },
  };
}

function isOpen(view: ViewModule, key: string): boolean | undefined {
  const row = framedView(SESSION, view)!.rows.find((one) => one.key === key);
  return row && "open" in row ? row.open : undefined;
}

const openPhases = () =>
  ["phase/1", "phase/2"].filter((key) => isOpen(plan, key));

/* The user presses the head, or the row `key`. */
function press(view: ViewModule, key: string): void {
  changeFold(SESSION.id, view, key, !isOpen(view, key), {} as Element);
}

function store(folds: Record<string, boolean>): void {
  storage.set(STORED, JSON.stringify([["made-up", folds]]));
  readStoredFolds();
}

function asksAt(arrangement: Arrangement, place: Place): boolean {
  vi.mocked(getJson).mockClear();
  BoardStore.detailRequest.value = null;
  LayoutStore.arrangement.value = arrangement;
  SelectionStore.place.value = place;
  askForDetails();
  return vi.mocked(getJson).mock.calls.length > 0;
}

test("the phase in progress has its tasks unfolded until the user chooses", () => {
  holdPlan();
  assert.deepStrictEqual(openPhases(), ["phase/1"]);
  press(plan, "phase/1");
  press(plan, "phase/2");
  assert.deepStrictEqual(openPhases(), ["phase/2"]);
  readStoredFolds();
  assert.deepStrictEqual(openPhases(), ["phase/2"]);
});

test("the folds of a plan are stored by the key of the phase, under the initiative's name", () => {
  holdPlan();
  press(plan, "phase/2");
  assert.strictEqual(storage.get(STORED), '[["made-up",{"phase/2":true}]]');
});

test("the completed phases are folded until a browser has stored that they are not", () => {
  holdPlan();
  assert.strictEqual(isOpen(plan, "completed"), false);
  storage.set(STORED, '[["made-up",{"completed":true}]]');
  readStoredFolds();
  assert.strictEqual(isOpen(plan, "completed"), true);
});

test("the fold of the completed phases is stored while it is open, and those of the phases stay as they are", () => {
  holdPlan();
  press(plan, "completed");
  assert.strictEqual(storage.get(STORED), '[["made-up",{"completed":true}]]');
  readStoredFolds();
  assert.strictEqual(isOpen(plan, "completed"), true);
  press(plan, "completed");
  assert.strictEqual(storage.get(STORED), "[]");

  store({ "phase/1": false, "phase/2": true });
  const phasesOnly = storage.get(STORED);
  press(plan, "completed");
  assert.deepStrictEqual(openPhases(), ["phase/2"]);
  press(plan, "completed");
  assert.deepStrictEqual(openPhases(), ["phase/2"]);
  assert.strictEqual(storage.get(STORED), phasesOnly);
});

test("the completed phases stay unfolded while another session is on screen", () => {
  BoardStore.sessions.value = [SESSION, { ...SESSION, id: "t", views: [] }];
  holdPlan();
  press(plan, "completed");
  selectSession("t", "items");
  selectSession(SESSION.id, "initiative");
  assert.strictEqual(isOpen(plan, "completed"), true);
});

test("the initiative as a whole is open, whatever is stored of it", () => {
  for (const section of [true, false]) {
    store({ section });
    assert.strictEqual(isOpen(plan, "section"), true);
  }
});

test("a fold set back to its default is no longer stored", () => {
  assert.strictEqual(isOpen(other, "section"), false);
  for (const key of ["section", "group"]) {
    if (key === "group") press(other, "section");
    const before = storage.get(other.folds!) ?? "[]";
    press(other, key);
    assert.notStrictEqual(storage.get(other.folds!), before, key);
    press(other, key);
    assert.strictEqual(storage.get(other.folds!), before, key);
  }
});

test("the plan is asked for at the place Initiative alone, whatever is stored of its folds", () => {
  const chosen: Record<string, boolean>[] = [{}, { section: false }];
  for (const folds of chosen) {
    store(folds);
    for (const arrangement of ARRANGEMENTS) {
      assert.strictEqual(asksAt(arrangement, "items"), false, arrangement);
      assert.strictEqual(asksAt(arrangement, "initiative"), true, arrangement);
    }
  }
});

test("the plan is not asked for on the kept board, only after the first read", () => {
  BoardStore.phase.value = "kept";
  assert.strictEqual(asksAt("desk", "initiative"), false);
  BoardStore.phase.value = "ready";
  assert.strictEqual(asksAt("desk", "initiative"), true);
});
