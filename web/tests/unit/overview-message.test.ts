/* What stands at the foot of the Overview: the message box, a line, or nothing. */

import { beforeEach, expect, test, vi } from "vitest";

import type { Session } from "../../src/payloads.ts";

const SESSION: Session = {
  id: "a",
  needsYou: 0,
  live: true,
  controllable: true,
  items: [],
};
const OVERVIEW = {
  overview: true,
  control: false,
  controlRail: false,
  sessionsRail: false,
};

/* What the modules around it say of the session on screen. */
const said = vi.hoisted(() => ({
  session: undefined as unknown,
  inHeader: false,
}));

vi.mock("../../src/sessions.ts", () => ({
  controlState: ({ live, controllable }: Session) =>
    live ? (controllable ? "live" : "unlinked") : "ended",
  currentSession: () => said.session,
  isEnded: ({ live }: Session) => !live,
  sessionShown: () => ({}),
  whyNoTerminal: () => "This session has ended.",
}));
vi.mock("../../src/session-standing.ts", () => ({
  sessionStanding: () => ({}),
}));
vi.mock("../../src/components/session-header.tsx", () => ({
  saysEnd: () => said.inHeader,
}));
vi.mock("../../src/stores/board.ts", () => ({ phase: { value: "ready" } }));
vi.mock("../../src/stores/layout.ts", () => ({
  arrangement: { value: "phone" },
}));

const { readOverviewMessage } = await import("../../src/overview-message.ts");
const BoardStore = await import("../../src/stores/board.ts");
const LayoutStore = await import("../../src/stores/layout.ts");

function read(
  fields: Partial<Session> & { starting?: true; unreadable?: string },
  shown = {},
) {
  said.session = { ...SESSION, ...fields };
  return readOverviewMessage({ ...OVERVIEW, ...shown });
}

beforeEach(() => {
  said.inHeader = false;
  BoardStore.phase.value = "ready";
  LayoutStore.arrangement.value = "phone";
});

test("a live session that takes messages has the box, only while Control is out of sight", () => {
  expect(read({ takesMessages: true })).toMatchObject({ form: "box" });
  expect(read({ takesMessages: true }, { controlRail: true })).toMatchObject({
    form: "box",
  });
  expect(read({ takesMessages: true }, { control: true })).toBeNull();
  expect(read({ takesMessages: true }, { overview: false })).toBeNull();
});

test("one that takes none has a line, which leads to Control where there is one", () => {
  const line = {
    form: "line",
    text: "Takes no messages from the board.",
  };
  expect(read({ takesMessages: false })).toMatchObject({
    ...line,
    leadsToControl: true,
  });
  expect(read({ takesMessages: false, controllable: false })).toMatchObject({
    ...line,
    leadsToControl: false,
  });
  expect(read({}), "from an older server").toMatchObject({ form: "none" });
});

test("an ended session has a line only where the header does not give the reason", () => {
  const ended = { live: false, takesMessages: true };
  expect(read(ended)).toMatchObject({
    form: "line",
    text: "This session has ended.",
    leadsToControl: false,
  });

  said.inHeader = true;
  expect(read(ended)).toMatchObject({ form: "none" });

  said.inHeader = false;
  LayoutStore.arrangement.value = "desk";
  expect(read(ended)).toMatchObject({ form: "none" });
  expect(read(ended, { overview: false })).toBeNull();
});

test("the kept board has at the foot what a board just read has", () => {
  BoardStore.phase.value = "kept";
  expect(read({ takesMessages: true })).toMatchObject({ form: "box" });
  expect(read({ takesMessages: false })).toMatchObject({
    form: "line",
    text: "Takes no messages from the board.",
  });
  expect(read({ live: false, takesMessages: true })).toMatchObject({
    form: "line",
    text: "This session has ended.",
  });
  expect(read({ unreadable: "No JSON." })).toMatchObject({ form: "none" });
  expect(read({ starting: true })).toBeNull();
});

test("nothing stands there before any board is there", () => {
  BoardStore.phase.value = "loading";
  expect(read({ takesMessages: true })).toBeNull();
});
