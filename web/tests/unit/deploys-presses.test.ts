import assert from "node:assert";
import { afterEach, beforeEach, test, vi } from "vitest";

import type { DeployEntry } from "../../src/payloads.ts";

const MOCKED = ["../../src/board-reading.ts", "../../src/deploys-reading.ts"];

beforeEach(() => vi.resetModules());
afterEach(() => {
  vi.unstubAllGlobals();
  for (const module of MOCKED) vi.doUnmock(module);
});

const ENTRY: DeployEntry = {
  url: "https://github.com/harbour/ferry-times/pull/12",
  repo: "ferry-times",
  number: 12,
  title: "Show the winter timetable",
  id: "7",
  owner: "harbour",
  order: 1,
  state: "queued",
  requestedBy: "owner",
  requestedAt: "2026-03-04T10:00:00Z",
  signals: [],
  runs: [],
  lines: [],
  section: "waiting",
  can: ["go_on", "note", "call_off", "resend"],
};

/* The presses on a page that has read a board, with a server that does what it is asked. */
async function loaded() {
  const sent: string[] = [];
  vi.stubGlobal("fetch", async (path: string) => {
    sent.push(path);
    return new Response("{}");
  });
  vi.doMock("../../src/board-reading.ts", () => ({ refresh: async () => {} }));
  vi.doMock("../../src/deploys-reading.ts", () => ({
    readDeploys: async () => {},
  }));
  const presses = await import("../../src/deploys-presses.ts");
  const store = await import("../../src/stores/deploys.ts");
  const board = await import("../../src/stores/board.ts");
  board.phase.value = "ready";
  return { presses, store, board, sent };
}

type Loaded = Awaited<ReturnType<typeof loaded>>;

const settled = () => new Promise((resolve) => setTimeout(resolve));

const PRESSES = [
  ["Go on", ({ presses }) => presses.pressEntry(ENTRY, "go_on")],
  [
    "Deploy without the note",
    ({ presses }) => presses.pressEntry(ENTRY, "without_note"),
  ],
  ["Call off", ({ presses }) => presses.pressEntry(ENTRY, "call_off")],
  ["Give up", ({ presses }) => presses.pressEntry(ENTRY, "give_up")],
  ["Send again", ({ presses }) => presses.pressEntry(ENTRY, "resend")],
  ["Save note", ({ presses }) => presses.saveNote(ENTRY.id)],
  ["Start a hub", ({ presses }) => presses.startHub()],
  ["Accept", ({ presses }) => presses.acceptHub("s1")],
] satisfies [string, (page: Loaded) => unknown][];

for (const [state, leave, back] of [
  [
    "while the host is away",
    ({ board }) => (board.offline.value = true),
    ({ board }) => (board.offline.value = false),
  ],
  [
    "over the kept board",
    ({ board }) => (board.phase.value = "kept"),
    ({ board }) => (board.phase.value = "ready"),
  ],
] satisfies [string, (page: Loaded) => unknown, (page: Loaded) => unknown][])
  for (const [name, press] of PRESSES)
    test(`"${name}" ${state} changes nothing, and is sent once by a press after it`, async () => {
      const page = await loaded();
      const { store, sent } = page;
      const asked = page.presses.pressKey(ENTRY.id, "call_off");
      const refused = { [ENTRY.id]: "It was refused.", hub: "It was refused." };
      store.confirming.value = asked;
      store.noteDrafts.value = { [ENTRY.id]: "after noon" };
      store.refusals.value = refused;

      leave(page);
      press(page);
      await settled();
      assert.deepStrictEqual(sent, []);
      assert.strictEqual(store.confirming.value, asked);
      assert.deepStrictEqual(store.noteDrafts.value, {
        [ENTRY.id]: "after noon",
      });
      assert.deepStrictEqual(store.refusals.value, refused);
      assert.deepStrictEqual(store.pressing.value, {});

      back(page);
      await settled();
      assert.deepStrictEqual(sent, []);
      press(page);
      await settled();
      assert.strictEqual(sent.length, 1);
    });
