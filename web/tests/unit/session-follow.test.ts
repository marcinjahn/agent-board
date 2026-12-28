import assert from "node:assert";
import { test } from "vitest";

import * as SessionFollow from "../../src/rules/session-follow.ts";
import type {
  FocusTarget,
  FollowInput,
  HadFocus,
  PlaceInput,
  PressEvent,
  SwitchInput,
} from "../../src/rules/session-follow.ts";

const {
  MAX_STEPS,
  WAIT_POLLS,
  target,
  decide,
  terminalSwitch,
  itemKey,
  itemPlace,
  focusAfter,
} = SessionFollow;

const LIVE = { live: true, controllable: true };
const ENDING = { live: false, controllable: true };
const KEPT = { live: false, controllable: false };

type State = { live: boolean; controllable: boolean; archived?: boolean };

function session(id: string, state: State) {
  return { id, ...state };
}

function input(overrides: Partial<FollowInput>): FollowInput {
  return {
    sid: "A",
    place: "control",
    sessions: [],
    moved: {},
    terminalShown: true,
    connectionOpen: true,
    endedByConnection: false,
    heldPolls: 0,
    ...overrides,
  };
}

test("exports the limits", () => {
  assert.strictEqual(MAX_STEPS, 10);
  assert.strictEqual(WAIT_POLLS, 2);
});

for (const place of ["control", "initiative", "items"] as const) {
  test(`a session that is gone and moved is followed, keeping the place ${place}`, () => {
    assert.deepStrictEqual(
      decide(
        input({
          place,
          sessions: [session("B", LIVE)],
          moved: { A: "B" },
        }),
      ),
      { action: "follow", sid: "B", place },
    );
  });
}

test("a session that is gone and not moved stays", () => {
  assert.deepStrictEqual(
    decide(input({ sessions: [session("B", LIVE)], moved: {} })),
    { action: "stay" },
  );
});

for (const [name, moved] of [
  ["absent", undefined],
  ["null", null],
  ["empty", {}],
  ["a string", "A"],
] satisfies [string, unknown][]) {
  test(`moved that is ${name} stays`, () => {
    assert.deepStrictEqual(
      decide(input({ sessions: [session("B", LIVE)], moved })),
      { action: "stay" },
    );
    assert.strictEqual(target("A", [session("B", LIVE)], moved), null);
  });
}

test("a kept session with its terminal on screen is followed", () => {
  assert.deepStrictEqual(
    decide(
      input({
        sessions: [session("A", KEPT), session("B", LIVE)],
        moved: { A: "B" },
        terminalShown: true,
      }),
    ),
    { action: "follow", sid: "B", place: "control" },
  );
});

test("a kept session with only the Overview shown stays", () => {
  assert.deepStrictEqual(
    decide(
      input({
        place: "items",
        sessions: [session("A", KEPT), session("B", LIVE)],
        moved: { A: "B" },
        terminalShown: false,
      }),
    ),
    { action: "stay" },
  );
});

test("a chain A to B to C with B kept is followed to C", () => {
  assert.deepStrictEqual(
    decide(
      input({
        sessions: [session("B", KEPT), session("C", LIVE)],
        moved: { A: "B", B: "C" },
      }),
    ),
    { action: "follow", sid: "C", place: "control" },
  );
});

test("a circle A to B to A is followed to B and terminates", () => {
  const sessions = [session("A", KEPT), session("B", LIVE)];
  assert.strictEqual(target("A", sessions, { A: "B", B: "A" }), "B");
  assert.deepStrictEqual(
    decide(input({ sessions, moved: { A: "B", B: "A" } })),
    { action: "follow", sid: "B", place: "control" },
  );
});

test("a chain longer than MAX_STEPS stops after MAX_STEPS steps", () => {
  const ids: string[] = [];
  const moved: Record<string, string> = {};
  for (let i = 0; i <= MAX_STEPS + 3; i++) ids.push(`S${i}`);
  for (let i = 0; i < ids.length - 1; i++) moved[ids[i]] = ids[i + 1];
  const sessions = ids.map((id) => session(id, LIVE));
  assert.strictEqual(target("S0", sessions, moved), `S${MAX_STEPS}`);
});

test("a target that is not in sessions stays", () => {
  assert.strictEqual(target("A", [], { A: "B" }), null);
  assert.deepStrictEqual(decide(input({ sessions: [], moved: { A: "B" } })), {
    action: "stay",
  });
});

test("a chain whose second step is not in sessions is followed to the first", () => {
  assert.strictEqual(
    target("A", [session("B", LIVE)], { A: "B", B: "C" }),
    "B",
  );
});

test("a target that has itself ended is followed", () => {
  const sessions = [session("B", ENDING)];
  assert.strictEqual(target("A", sessions, { A: "B" }), "B");
  assert.deepStrictEqual(decide(input({ sessions, moved: { A: "B" } })), {
    action: "follow",
    sid: "B",
    place: "control",
  });
});

test("a live session with a stale entry in moved stays", () => {
  assert.deepStrictEqual(
    decide(
      input({
        sessions: [session("A", LIVE), session("B", LIVE)],
        moved: { A: "B" },
      }),
    ),
    { action: "stay" },
  );
});

test("the page holds twice between the two hooks, then stays", () => {
  const base = { sessions: [session("A", ENDING)], moved: {} };
  assert.deepStrictEqual(decide(input({ ...base, heldPolls: 0 })), {
    action: "hold",
  });
  assert.deepStrictEqual(decide(input({ ...base, heldPolls: 1 })), {
    action: "hold",
  });
  assert.deepStrictEqual(decide(input({ ...base, heldPolls: WAIT_POLLS })), {
    action: "stay",
  });
});

test("after a hold, the move with the session gone is followed", () => {
  assert.deepStrictEqual(
    decide(
      input({
        sessions: [session("B", LIVE)],
        moved: { A: "B" },
        heldPolls: 1,
      }),
    ),
    { action: "follow", sid: "B", place: "control" },
  );
});

test("after a hold, the move with the session kept is followed", () => {
  assert.deepStrictEqual(
    decide(
      input({
        sessions: [session("A", KEPT), session("B", LIVE)],
        moved: { A: "B" },
        heldPolls: 1,
        terminalShown: true,
      }),
    ),
    { action: "follow", sid: "B", place: "control" },
  );
});

test("a session the server said ended is not held", () => {
  for (const connectionOpen of [true, false]) {
    assert.deepStrictEqual(
      decide(
        input({
          sessions: [session("A", ENDING)],
          endedByConnection: true,
          connectionOpen,
        }),
      ),
      { action: "stay" },
    );
  }
});

test("a session without a terminal connection is not held", () => {
  assert.deepStrictEqual(
    decide(input({ sessions: [session("A", ENDING)], connectionOpen: false })),
    { action: "stay" },
  );
});

test("a session whose terminal is not shown is not held", () => {
  assert.deepStrictEqual(
    decide(input({ sessions: [session("A", ENDING)], terminalShown: false })),
    { action: "stay" },
  );
});

test("only own properties of moved are read", () => {
  const moved = Object.create({ A: "B" });
  const sessions = [session("B", LIVE)];
  assert.strictEqual(target("A", sessions, moved), null);
  assert.deepStrictEqual(decide(input({ sessions, moved })), {
    action: "stay",
  });
});

function switched(overrides: Partial<SwitchInput>) {
  return terminalSwitch({
    state: "live",
    from: "A",
    shown: "A",
    focusInTerminal: true,
    ...overrides,
  });
}

test("following a moved session keeps the size, the message, and the focus that was in the terminal", () => {
  assert.deepStrictEqual(switched({}), {
    keepSize: true,
    focus: true,
    keepMessage: true,
  });
});

test("a starting session that registered keeps the size, and the focus that was in the terminal", () => {
  assert.deepStrictEqual(
    switched({ from: "starting:board-1", shown: "starting:board-1" }),
    { keepSize: true, focus: true, keepMessage: true },
  );
});

test("a focus outside the terminal is left alone when the page follows a session", () => {
  for (const sid of ["A", "starting:board-1"]) {
    assert.deepStrictEqual(
      switched({ from: sid, shown: sid, focusInTerminal: false }),
      { keepSize: true, focus: false, keepMessage: true },
    );
  }
});

for (const [name, overrides] of [
  ["another session's tab", { from: null }],
  ["the first session shown", { from: null, shown: null }],
  ["no session", { from: null, state: null }],
  ["a session that ended", { from: null, state: "ended" }],
  ["a followed session that has ended", { state: "ended" }],
  ["a Control view without a terminal", { state: "unlinked" }],
  ["a follow from a session that was not on screen", { shown: "C" }],
] satisfies [string, Partial<SwitchInput>][]) {
  test(`${name} takes over neither size, focus nor message`, () => {
    assert.deepStrictEqual(switched(overrides), {
      keepSize: false,
      focus: false,
      keepMessage: false,
    });
  });
}

type Items = { id: string; title?: string }[];

/* Where the answer goes that was typed in the row of item "first", drawn from session A. */
function placed(
  overrides: Partial<PlaceInput<Items[number]>> & {
    moved?: Record<string, string>;
  },
) {
  return itemPlace({
    sid: "A",
    itemId: "first",
    sessions: [session("A", LIVE), session("B", LIVE)],
    itemsBy: {
      A: [{ id: "first", title: "of A" }],
      B: [{ id: "first", title: "of B" }],
    },
    ...overrides,
  });
}

test("a row's answer is for the item of the session the row was drawn from", () => {
  assert.deepStrictEqual(placed({}), {
    item: { id: "first", title: "of A" },
    missing: null,
  });
});

test("a row's answer is for the item of its session when that is archived or has ended", () => {
  for (const state of [{ ...LIVE, archived: true }, ENDING, KEPT]) {
    const sessions = [session("A", state), session("B", LIVE)];
    assert.strictEqual(placed({ sessions }).item!.title, "of A");
  }
});

test("a row's answer goes nowhere when its session is gone, whatever items others have", () => {
  assert.deepStrictEqual(
    placed({
      sessions: [session("B", LIVE)],
      itemsBy: { B: [{ id: "first" }] },
    }),
    { item: null, missing: "session" },
  );
});

test("a row's answer goes nowhere when its session no longer has the item", () => {
  const boards: Record<string, Items>[] = [{ A: [], B: [{ id: "first" }] }, {}];
  for (const itemsBy of boards) {
    assert.deepStrictEqual(placed({ itemsBy }), {
      item: null,
      missing: "item",
    });
  }
});

test("a row's answer goes nowhere when its session is gone, also when the page has a successor for the sid", () => {
  const sessions = [session("B", LIVE)];
  const moved = { A: "B" };
  assert.strictEqual(target("A", sessions, moved), "B");
  assert.deepStrictEqual(
    placed({ sessions, itemsBy: { B: [{ id: "first" }] }, moved }),
    { item: null, missing: "session" },
  );
});

test("items of the same id in two sessions have different keys", () => {
  assert.notStrictEqual(itemKey("A", "first"), itemKey("B", "first"));
});

/* Which element gets the focus back that was on the checkbox of item "first" of session A, on a page
   that now holds `elements`. */
function focused(
  elements: Record<string, FocusTarget>,
  overrides?: Partial<HadFocus>,
) {
  return focusAfter(
    {
      id: "chk-first",
      row: "it-first",
      item: itemKey("A", "first"),
      ...overrides,
    },
    (id) => elements[id] || null,
  );
}

function rowElements(sid: string, disabled: boolean) {
  const item = itemKey(sid, "first");
  return {
    "chk-first": { item, disabled },
    "it-first": { item, disabled: false },
  };
}

test("the focus goes back to the same control of the same item", () => {
  assert.strictEqual(focused(rowElements("A", false)), "chk-first");
});

test("the focus goes to the item's row when its control is gone or disabled", () => {
  assert.strictEqual(focused(rowElements("A", true)), "it-first");
  const { "it-first": row } = rowElements("A", false);
  assert.strictEqual(focused({ "it-first": row }), "it-first");
});

test("while a row is replaced, the focus in another item's answer field stays with that field", () => {
  const item = itemKey("A", "second");
  const memo = { id: "ans-second", row: "it-second", item };
  const elements = {
    ...rowElements("A", false),
    "ans-second": { item, disabled: false },
    "it-second": { item, disabled: false },
  };
  assert.strictEqual(focused(elements, memo), "ans-second");
});

test("the focus never goes to an item of the same id in another session", () => {
  for (const disabled of [false, true]) {
    assert.strictEqual(focused(rowElements("B", disabled)), null);
  }
  assert.strictEqual(
    focused(rowElements("B", false), { id: "it-first" }),
    null,
  );
});

test("the focus goes back to what belongs to no item, whichever session is shown", () => {
  const memo = { id: "ended-toggle", row: null, item: null };
  const toggle = { item: null, disabled: false };
  assert.strictEqual(focused({ "ended-toggle": toggle }, memo), "ended-toggle");
  assert.strictEqual(
    focused({ "ended-toggle": { ...toggle, disabled: true } }, memo),
    null,
  );
});

test("the focus goes nowhere when what had it is gone", () => {
  assert.strictEqual(focused({}), null);
  assert.strictEqual(focused({}, { id: "", row: null, item: null }), null);
});

const PRESS = { type: "mousedown", button: 0, buttons: 1, onControl: true };

function pressedAfter(...events: PressEvent[]) {
  return events.reduce(SessionFollow.pressed, false);
}

test("a press on a control lasts until its button is released, wherever the mouse is", () => {
  const away = { type: "mousemove", button: 0, buttons: 1, onControl: false };
  const release = { type: "mouseup", button: 0, buttons: 0, onControl: false };
  assert.strictEqual(pressedAfter(PRESS), true);
  assert.strictEqual(pressedAfter(PRESS, away), true);
  assert.strictEqual(pressedAfter(PRESS, away, release), false);
});

test("a press beside the controls or with another button holds nothing", () => {
  assert.strictEqual(pressedAfter({ ...PRESS, onControl: false }), false);
  assert.strictEqual(pressedAfter({ ...PRESS, button: 2, buttons: 2 }), false);
});

test("another button pressed and released meanwhile does not end the press", () => {
  const second = { type: "mousedown", button: 2, buttons: 3, onControl: false };
  const released = { type: "mouseup", button: 2, buttons: 1, onControl: true };
  assert.strictEqual(pressedAfter(PRESS, second, released), true);
});

test("a press whose release the page is not told of still ends", () => {
  for (const end of [
    { type: "pointercancel", button: 0, buttons: 0, onControl: true },
    { type: "blur", onControl: false },
    { type: "mousemove", button: 0, buttons: 0, onControl: true },
  ]) {
    assert.strictEqual(pressedAfter(PRESS, end), false, end.type);
  }
});
