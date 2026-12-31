/* How the terminal of a paired browser connects. What it draws is stood in for. */

import assert from "node:assert";
import { afterEach, beforeEach, test, vi } from "vitest";

const DRAWING = [
  "../../src/components/terminal-frame.tsx",
  "../../src/control-view.ts",
  "../../src/css-values.ts",
  "../../src/image-line.ts",
  "../../src/page.tsx",
  "../../src/redraw.ts",
  "../../src/selected-session.ts",
  "../../src/sessions.ts",
  "../../src/terminal-input.ts",
  "../../src/terminal-look.ts",
  "../../src/terminal-queries.ts",
  "../../src/terminal-room.ts",
  "@xterm/xterm/lib/xterm.js",
];

/* The addresses of the sockets the page opened. */
let sockets: string[] = [];
/* The asks for a ticket that have no answer yet. */
let asks: PromiseWithResolvers<Response>[] = [];

beforeEach(() => {
  vi.resetModules();
  vi.useFakeTimers();
  sockets = [];
  asks = [];
  stubBrowser();
  standIn();
});

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
  for (const module of DRAWING) vi.doUnmock(module);
});

function stubBrowser(): void {
  vi.stubGlobal("window", {
    setTimeout: (act: () => void, delay: number) => setTimeout(act, delay),
  });
  vi.stubGlobal("document", {
    hidden: false,
    hasFocus: () => true,
    createElement: () => ({}),
  });
  vi.stubGlobal("location", {
    protocol: "http:",
    host: "pc.lan",
    pathname: "/",
  });
  vi.stubGlobal(
    "WebSocket",
    class {
      close() {}
      constructor(address: string) {
        sockets.push(address);
      }
    },
  );
  /* An abort does not reject here, so that an answer can still arrive after it. */
  vi.stubGlobal("fetch", () => {
    const ask = Promise.withResolvers<Response>();
    asks.push(ask);
    return ask.promise;
  });
}

function standIn(): void {
  const nothing = () => {};
  const modules: Record<string, Record<string, unknown>> = {
    "../../src/components/terminal-frame.tsx": { fillFrame: nothing },
    "../../src/control-view.ts": {
      CONTROL_MARKS: {},
      inputsNow: nothing,
      leaveTerminal: nothing,
      showControlState: nothing,
      showTerminalKeys: nothing,
    },
    "../../src/css-values.ts": { cssValue: () => "" },
    "../../src/image-line.ts": {
      closeImageLine: nothing,
      openImageLine: nothing,
    },
    "../../src/page.tsx": {
      cutAdjustment: nothing,
      drawBar: nothing,
      drawControl: nothing,
    },
    "../../src/redraw.ts": { redraw: nothing },
    "../../src/selected-session.ts": { startingSessionEnded: nothing },
    "../../src/sessions.ts": {
      controlState: () => "live",
      sessionOf: () => ({}),
      startingListed: () => true,
      startingOver: () => null,
    },
    "../../src/terminal-input.ts": {
      CTRL_V: "",
      pressKey: nothing,
      sendAside: nothing,
      sendInput: nothing,
      sendTerminal: nothing,
    },
    "../../src/terminal-look.ts": {
      sizeFont: nothing,
      terminalTheme: nothing,
    },
    "../../src/terminal-queries.ts": {
      answerQueriesOnlyAsResponder: nothing,
    },
    "../../src/terminal-room.ts": {
      fittingSize: nothing,
      placeTerminal: nothing,
      rescaleTerminal: nothing,
    },
    "@xterm/xterm/lib/xterm.js": {
      default: {
        Terminal: class {
          open = nothing;
          attachCustomKeyEventHandler = nothing;
          onRender = nothing;
          onResize = nothing;
          onData = nothing;
          onBinary = nothing;
          dispose = nothing;
        },
      },
    },
  };
  for (const [module, standing] of Object.entries(modules))
    vi.doMock(module, () => standing);
}

async function pairedPage() {
  const Pairing = await import("../../src/stores/pairing.ts");
  Pairing.keepDevice({ token: "a-made-up-token", name: "Test browser" });
  const Store = await import("../../src/stores/terminal.ts");
  const Terminal = await import("../../src/terminal.ts");
  const show = (sid: string) => {
    Store.terminal.value = Terminal.openTerminal(sid);
  };
  return { show, Terminal };
}

/* Answers the ask and lets the page take the answer in. */
async function answer(index: number, ticket: string): Promise<void> {
  asks[index]!.resolve(new Response(JSON.stringify({ ticket })));
  await vi.advanceTimersByTimeAsync(1);
}

const address = (sid: string, ticket: string) =>
  `ws://pc.lan/api/sessions/${sid}/terminal?ticket=${ticket}`;

test("an unpaired browser connects at once and asks for nothing", async () => {
  const Terminal = await import("../../src/terminal.ts");

  Terminal.openTerminal("s1");

  assert.deepStrictEqual(sockets, ["ws://pc.lan/api/sessions/s1/terminal"]);
  assert.strictEqual(asks.length, 0);
});

test("a paired browser asks a ticket before every connect", async () => {
  const { show, Terminal } = await pairedPage();

  show("s1");
  Terminal.wakeTerminal();
  assert.strictEqual(asks.length, 1);
  assert.deepStrictEqual(sockets, []);
  await answer(0, "t1");
  await vi.waitFor(() =>
    assert.deepStrictEqual(sockets, [address("s1", "t1")]),
  );

  Terminal.closeTerminal();
  show("s1");
  await answer(1, "t2");
  await vi.waitFor(() =>
    assert.deepStrictEqual(sockets, [address("s1", "t1"), address("s1", "t2")]),
  );
});

test("a terminal switched while its ticket is on the way opens no socket", async () => {
  const { show, Terminal } = await pairedPage();

  show("s1");
  Terminal.closeTerminal();
  show("s2");
  await answer(0, "t1");
  await answer(1, "t2");

  await vi.waitFor(() =>
    assert.deepStrictEqual(sockets, [address("s2", "t2")]),
  );
});

test("a failed ticket is asked again after the delay of a failed connection", async () => {
  const { show } = await pairedPage();

  show("s1");
  asks[0]!.reject(new TypeError("no server"));
  await vi.advanceTimersByTimeAsync(999);
  assert.strictEqual(asks.length, 1);
  await vi.advanceTimersByTimeAsync(1);
  assert.strictEqual(asks.length, 2);
  assert.deepStrictEqual(sockets, []);
});
