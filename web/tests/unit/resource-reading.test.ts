import assert from "node:assert";
import { afterEach, beforeEach, test, vi } from "vitest";

import type { MachineReply } from "../../src/payloads.ts";
import measuring from "../fixtures/payloads/machine-measuring.ts";
import metered from "../fixtures/payloads/machine.ts";
import off from "../fixtures/payloads/usage-off.ts";
import told from "../fixtures/payloads/usage.ts";

const MINUTE = 60_000;
const ROUND_MS = 5000;

const unmetered: MachineReply = {
  cpu: { state: "not_available", history: [] },
  memory: { state: "not_available", history: [] },
  sessions: { state: "not_available", list: [] },
};

beforeEach(() => {
  vi.resetModules();
  vi.useFakeTimers();
});

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

const wait = (ms: number) => vi.advanceTimersByTimeAsync(ms);

type Asked = {
  url: string;
  at: number;
  signal: AbortSignal;
  answer: (body: unknown, status?: number) => Promise<unknown>;
  fail: () => Promise<unknown>;
};

/* The asking, begun on a page whose server answers when the test says so. A page that has not reached
   its host yet shows the kept board. */
async function started({ hidden = false, reached = true } = {}) {
  const asked: Asked[] = [];
  const page = Object.assign(new EventTarget(), { hidden });
  vi.stubGlobal("document", page);
  vi.stubGlobal("fetch", (url: string, { signal }: { signal: AbortSignal }) => {
    const { promise, resolve, reject } = Promise.withResolvers<Response>();
    signal.addEventListener("abort", () => reject(signal.reason));
    asked.push({
      url,
      at: Date.now(),
      signal,
      answer: (body, status = 200) => {
        resolve(new Response(JSON.stringify(body), { status }));
        return wait(0);
      },
      fail: () => {
        reject(new TypeError("Failed to fetch"));
        return wait(0);
      },
    });
    return promise;
  });
  const { followResources } = await import("../../src/resource-reading.ts");
  const { usage } = await import("../../src/stores/usage.ts");
  const { machine } = await import("../../src/stores/machine.ts");
  const BoardStore = await import("../../src/stores/board.ts");
  BoardStore.phase.value = reached ? "ready" : "kept";
  followResources();
  await wait(0);
  const of = (route: string) => asked.filter(({ url }) => url === route);
  return {
    asked,
    usage,
    machine,
    usageAsks: () => of("api/usage"),
    machineAsks: () => of("api/machine"),
    async show(isHidden: boolean) {
      page.hidden = isHidden;
      page.dispatchEvent(new Event("visibilitychange"));
      await wait(0);
    },
    /** A read of the board has failed. */
    async lose() {
      BoardStore.offline.value = true;
      await wait(0);
    },
    /** A read of the board has succeeded, in the order in which the page takes it in. */
    async reach() {
      BoardStore.offline.value = false;
      BoardStore.phase.value = "ready";
      await wait(0);
    },
  };
}

const last = (asks: Asked[]) => asks[asks.length - 1]!;

test("a page in sight asks for both at once and holds the answers with their time", async () => {
  const { asked, usage, machine, usageAsks, machineAsks } = await started();
  assert.deepStrictEqual(
    asked.map(({ url }) => url),
    ["api/usage", "api/machine"],
  );
  assert.deepStrictEqual(usage.value, { kind: "awaited" });
  await wait(300);
  const at = Date.now();
  await last(usageAsks()).answer(told);
  await last(machineAsks()).answer(metered);
  assert.deepStrictEqual(usage.value, { kind: "answered", reply: told, at });
  assert.deepStrictEqual(machine.value, {
    kind: "answered",
    reply: metered,
    at,
  });
});

test("nothing is asked while the page is out of sight, and both at once when it comes back", async () => {
  const { asked, show } = await started({ hidden: true });
  await wait(10 * MINUTE);
  assert.strictEqual(asked.length, 0);
  await show(false);
  assert.strictEqual(asked.length, 2);
});

test("a page that goes out of sight stops asking", async () => {
  const { asked, usageAsks, machineAsks, show } = await started();
  await last(usageAsks()).answer(told);
  await last(machineAsks()).answer(metered);
  await show(true);
  await wait(10 * MINUTE);
  assert.strictEqual(asked.length, 2);
});

test("the usage is asked for once a minute, however long the request takes", async () => {
  const { usageAsks } = await started();
  await wait(7000);
  await last(usageAsks()).answer(told);
  await wait(MINUTE - 7001);
  assert.strictEqual(usageAsks().length, 1);
  await wait(1);
  assert.strictEqual(usageAsks().length, 2);
});

test("hiding and showing the page asks for the usage no more than once a minute", async () => {
  const { usageAsks, show } = await started();
  await last(usageAsks()).answer(told);
  for (let turn = 0; turn < 11; turn++) {
    await show(true);
    await wait(2000);
    await show(false);
    await wait(3000);
  }
  assert.strictEqual(usageAsks().length, 1);
  await wait(MINUTE - 55_000);
  assert.strictEqual(usageAsks().length, 2);
  assert.strictEqual(usageAsks()[1]!.at - usageAsks()[0]!.at, MINUTE);

  await last(usageAsks()).answer(told);
  await show(true);
  await wait(2 * MINUTE);
  await show(false);
  assert.strictEqual(usageAsks().length, 3);
});

test("the machine is asked for five seconds after each answer, never twice at once", async () => {
  const { machineAsks, show } = await started();
  await wait(12_000);
  await show(true);
  await show(false);
  assert.strictEqual(machineAsks().length, 1);
  await last(machineAsks()).answer(measuring);
  await wait(ROUND_MS - 1);
  assert.strictEqual(machineAsks().length, 1);
  await wait(1);
  assert.strictEqual(machineAsks().length, 2);
});

test("a machine that comes back into sight is asked for at once", async () => {
  const { machineAsks, show } = await started();
  await last(machineAsks()).answer(metered);
  await show(true);
  await wait(1000);
  await show(false);
  assert.strictEqual(machineAsks().length, 2);
});

test("a machine's answer that says nothing new is not taken, a usage's dates anew", async () => {
  const { usage, machine, usageAsks, machineAsks } = await started();
  await last(usageAsks()).answer(told);
  await last(machineAsks()).answer(metered);
  const [usageBefore, machineBefore] = [usage.value, machine.value];
  await wait(ROUND_MS);
  await last(machineAsks()).answer(metered);
  assert.strictEqual(machine.value, machineBefore);
  await wait(MINUTE);
  await last(usageAsks()).answer(told);
  assert.notStrictEqual(usage.value, usageBefore);
  await last(machineAsks()).answer(measuring);
  assert.notStrictEqual(machine.value, machineBefore);
});

test("a request without an answer is given up after twenty seconds", async () => {
  const { machine, machineAsks } = await started();
  await wait(19_999);
  assert.strictEqual(last(machineAsks()).signal.aborted, false);
  await wait(1);
  assert.strictEqual(last(machineAsks()).signal.aborted, true);
  assert.deepStrictEqual(machine.value, { kind: "awaited" });
  await wait(ROUND_MS);
  assert.strictEqual(machineAsks().length, 2);
});

test("a request that brings no answer keeps the last one and is made again", async () => {
  const { usage, machine, usageAsks, machineAsks } = await started();
  await last(usageAsks()).answer(told);
  await last(machineAsks()).answer(metered);
  const held = [usage.value, machine.value];
  await wait(ROUND_MS);
  await last(machineAsks()).fail();
  await wait(ROUND_MS);
  await last(machineAsks()).answer({ error: "busy" }, 500);
  await wait(ROUND_MS);
  await last(machineAsks()).answer("no such thing");
  await wait(MINUTE);
  await last(usageAsks()).fail();
  assert.strictEqual(usage.value, held[0]);
  assert.strictEqual(machine.value, held[1]);
  await wait(MINUTE);
  assert.strictEqual(usageAsks().length, 3);
});

test("a server without the routes is not asked again", async () => {
  const { asked, usage, machine, usageAsks, machineAsks, show } =
    await started();
  await last(usageAsks()).answer("not found", 404);
  await last(machineAsks()).answer("not found", 404);
  assert.deepStrictEqual(usage.value, { kind: "absent" });
  assert.deepStrictEqual(machine.value, { kind: "absent" });
  await wait(2 * MINUTE);
  await show(true);
  await show(false);
  await wait(2 * MINUTE);
  assert.strictEqual(asked.length, 2);
});

test("usage that is switched off is not asked for again", async () => {
  const { usageAsks, show } = await started();
  await last(usageAsks()).answer(off);
  await wait(2 * MINUTE);
  await show(true);
  await show(false);
  await wait(2 * MINUTE);
  assert.strictEqual(usageAsks().length, 1);
});

test("a machine of which neither meter can be told is asked for once a minute", async () => {
  const { machineAsks, show } = await started();
  await last(machineAsks()).answer(unmetered);
  await show(true);
  await show(false);
  await wait(MINUTE - 1);
  assert.strictEqual(machineAsks().length, 1);
  await wait(1);
  assert.strictEqual(machineAsks().length, 2);
  await last(machineAsks()).answer(metered);
  await wait(ROUND_MS);
  assert.strictEqual(machineAsks().length, 3);
});

test("nothing is asked over the kept board, and both at once with the first read", async () => {
  const { asked, lose, reach, show } = await started({ reached: false });
  await wait(2 * MINUTE);
  await lose();
  await show(true);
  await show(false);
  await wait(2 * MINUTE);
  assert.strictEqual(asked.length, 0);
  await reach();
  assert.deepStrictEqual(
    asked.map(({ url }) => url),
    ["api/usage", "api/machine"],
  );
});

test("a host that is no longer reached is asked nothing, and a request under way is given up", async () => {
  const { asked, usage, usageAsks, machineAsks, lose, reach } = await started();
  const [usageAsk, machineAsk] = [last(usageAsks()), last(machineAsks())];
  await lose();
  assert.strictEqual(usageAsk.signal.aborted, true);
  assert.strictEqual(machineAsk.signal.aborted, true);
  await wait(10 * MINUTE);
  assert.strictEqual(asked.length, 2);

  await reach();
  assert.strictEqual(asked.length, 4);
  await last(usageAsks()).answer(told);
  assert.strictEqual(usage.value.kind, "answered");
});

test("a host that is reached again is asked for both once at once, then at the usual pace", async () => {
  const { usageAsks, machineAsks, lose, reach } = await started();
  await last(usageAsks()).answer(told);
  await last(machineAsks()).answer(metered);
  await wait(1000);
  await lose();
  await wait(2000);
  await reach();
  assert.strictEqual(usageAsks().length, 2);
  assert.strictEqual(machineAsks().length, 2);

  await last(usageAsks()).answer(told);
  await last(machineAsks()).answer(metered);
  await wait(ROUND_MS - 1);
  assert.strictEqual(machineAsks().length, 2);
  await wait(1);
  assert.strictEqual(machineAsks().length, 3);
  await wait(MINUTE - ROUND_MS - 1);
  assert.strictEqual(usageAsks().length, 2);
  await wait(1);
  assert.strictEqual(usageAsks().length, 3);
});

for (const { what, usageBody, machineBody, status, machinePerMinute } of [
  {
    what: "routes that are absent",
    usageBody: "not found",
    machineBody: "not found",
    status: 404,
    machinePerMinute: 0,
  },
  {
    what: "a usage that is switched off and an unmetered machine",
    usageBody: off,
    machineBody: unmetered,
    status: 200,
    machinePerMinute: 1,
  },
])
  test(`${what} are asked for once more when the host is reached again, and stay as they were until then`, async () => {
    const { usage, machine, usageAsks, machineAsks, lose, reach } =
      await started();
    await last(usageAsks()).answer(usageBody, status);
    await last(machineAsks()).answer(machineBody, status);
    const held = [usage.value, machine.value];
    await lose();
    await wait(1000);
    await reach();
    assert.strictEqual(usageAsks().length, 2);
    assert.strictEqual(machineAsks().length, 2);
    assert.strictEqual(usage.value, held[0]);
    assert.strictEqual(machine.value, held[1]);

    await last(usageAsks()).answer(usageBody, status);
    await last(machineAsks()).answer(machineBody, status);
    await wait(MINUTE);
    assert.strictEqual(usageAsks().length, 2);
    assert.strictEqual(machineAsks().length, 2 + machinePerMinute);
  });

test("a host that is reached again out of sight is asked when the page comes into sight", async () => {
  const { asked, usageAsks, machineAsks, lose, reach, show } = await started();
  await last(usageAsks()).answer(told);
  await last(machineAsks()).answer("not found", 404);
  await lose();
  await show(true);
  await reach();
  await wait(1000);
  assert.strictEqual(asked.length, 2);
  await show(false);
  assert.strictEqual(usageAsks().length, 2);
  assert.strictEqual(machineAsks().length, 2);
});

test("a 404 from before the page learns that the host is away is undone by the host's next answer", async () => {
  const { usage, machine, usageAsks, machineAsks, lose, reach } =
    await started();
  await last(usageAsks()).answer("not found", 404);
  await last(machineAsks()).answer("not found", 404);
  await lose();
  await reach();
  /* The host is back and too busy to answer yet: it is not taken for one without the routes. */
  await last(usageAsks()).answer("busy", 503);
  await last(machineAsks()).fail();
  assert.deepStrictEqual(usage.value, { kind: "absent" });
  await wait(MINUTE);
  await last(usageAsks()).answer(told);
  await last(machineAsks()).answer(metered);
  assert.strictEqual(usage.value.kind, "answered");
  assert.strictEqual(machine.value.kind, "answered");
});

test("a 404 that comes once the page knows that the host is away is not taken", async () => {
  const { usage, machine, usageAsks, machineAsks, lose } = await started();
  /* The answers are there already when the read of the board fails. */
  const answers = [
    last(usageAsks()).answer("not found", 404),
    last(machineAsks()).answer("not found", 404),
  ];
  await lose();
  await Promise.all(answers);
  assert.deepStrictEqual(usage.value, { kind: "awaited" });
  assert.deepStrictEqual(machine.value, { kind: "awaited" });
});

test("the machine's answer is let go with the host, and the usage's is kept", async () => {
  const { usage, machine, usageAsks, machineAsks, lose, reach } =
    await started();
  await last(usageAsks()).answer(told);
  await last(machineAsks()).answer(metered);
  const usageBefore = usage.value;
  await lose();
  assert.deepStrictEqual(machine.value, { kind: "awaited" });
  assert.strictEqual(usage.value, usageBefore);
  await reach();
  assert.deepStrictEqual(machine.value, { kind: "awaited" });
  await last(machineAsks()).answer(metered);
  assert.strictEqual(machine.value.kind, "answered");
});
