// What a script needs to look at the page in a browser: the Playwright package and the browser of the
// page's own tests in `web/`, and a stand-in for the terminals of made-up sessions.

import fs from "node:fs";
import { createRequire } from "node:module";
import path from "node:path";
import { fileURLToPath } from "node:url";

const WEB = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "..",
  "..",
  "web",
);

function loadPlaywright() {
  try {
    return createRequire(path.join(WEB, "package.json"))("@playwright/test");
  } catch (error) {
    if (error.code !== "MODULE_NOT_FOUND") throw error;
    throw new Error(
      `The Playwright package is not installed: run "npm ci --ignore-scripts" in ${WEB}.`,
    );
  }
}

/**
 * A browser with a home of its own, which ends with `run`. The caller handles the signals that end
 * the program.
 *
 * @param {import("./throwaway-board.mjs").ThrowawayRun} run
 * @param {{args?: string[], env?: Record<string, string>}} [options] what the browser is started
 *   with, its environment besides the run's own
 */
export async function openBrowser(run, { args = [], env } = {}) {
  const { chromium } = loadPlaywright();
  const home = path.join(run.directory, "browser", "home");
  const temporary = path.join(run.directory, "browser", "tmp");
  for (const directory of [home, temporary])
    fs.mkdirSync(directory, { recursive: true });
  // Playwright keeps the browser's profile there, and an interrupted run ends before it is removed.
  process.env.TMPDIR = temporary;
  const browser = await chromium
    .launch({
      args,
      env: {
        PATH: "/usr/bin:/bin",
        LANG: "C.UTF-8",
        HOME: home,
        TMPDIR: temporary,
        ...env,
      },
      // Playwright's own handlers would end the program before the caller's have closed it.
      handleSIGINT: false,
      handleSIGTERM: false,
      handleSIGHUP: false,
    })
    .catch((error) => {
      if (!error.message.includes("Executable doesn't exist")) throw error;
      throw new Error(
        `Playwright's browser is not installed: run "npx playwright install --only-shell chromium" in ${WEB}.`,
      );
    });
  run.onEnd(() => browser.close());
  return browser;
}

/**
 * Answers every terminal the page of `tab` opens with a session that has written `output`. A session
 * of a `fixedSize` keeps that size; any other follows the size the page has room for. `output` is
 * the bytes, or what draws them for a number of columns, which such a session then does again at
 * every size it takes, as a program does.
 *
 * Returns what loses the connection for good: it closes the open one, and every further one is
 * closed before it opens.
 */
export async function routeTerminals(tab, output, fixedSize) {
  const draws = typeof output === "function";
  let connection = null;
  let refuses = false;
  await tab.routeWebSocket(
    /\/api\/(sessions|start)\/[^/]+\/terminal$/,
    (socket) => {
      if (refuses) return socket.close();
      connection = socket;
      const size = (cols, rows) =>
        socket.send(JSON.stringify({ type: "size", cols, rows }));
      socket.send(JSON.stringify({ type: "reset" }));
      size(fixedSize?.cols ?? 80, fixedSize?.rows ?? 24);
      socket.send(JSON.stringify({ type: "responder", responder: true }));
      // Terminal output goes in binary frames.
      const write = (text) => socket.send(Buffer.from(text, "utf8"));
      write(draws ? output(fixedSize?.cols ?? 80) : output);
      if (fixedSize) return;
      // The session takes the size the page has room for.
      socket.onMessage((message) => {
        if (typeof message !== "string") return;
        const { type, cols, rows } = JSON.parse(message);
        if (type !== "fit") return;
        size(cols, rows);
        // Over an erased screen and scrollback, so that nothing of the width before stays.
        if (draws) write("\x1b[2J\x1b[3J\x1b[H" + output(cols));
      });
    },
  );
  return async () => {
    refuses = true;
    await connection?.close();
  };
}
