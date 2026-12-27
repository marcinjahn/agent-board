import assert from "node:assert";
import { readFileSync, writeFileSync } from "node:fs";
import { test } from "vitest";

import { asText, recordings } from "./terminal-size-recording.ts";

const FILE = new URL("../fixtures/terminal-size-sessions.json", import.meta.url);
const WRITE_COMMAND =
  "WRITE_TERMINAL_SIZE_SESSIONS=1 npx vitest run tests/unit/terminal-size-recording.test.ts";

test("the sessions that board-server and the session host are compared with are the model's", () => {
  const made = asText(recordings());
  if (process.env.WRITE_TERMINAL_SIZE_SESSIONS === "1") return writeFileSync(FILE, made);
  const [held, lines] = [readFileSync(FILE, "utf8").split("\n"), made.split("\n")];
  const at = lines.findIndex((line, index) => line !== held[index]);
  if (at < 0 && held.length === lines.length) return;
  assert.fail(
    `the recorded sessions differ from the model's, first at line ${at < 0 ? lines.length : at + 1}\n` +
      `file:  ${held[at]}\nmodel: ${lines[at]}\n` +
      `If the change is meant, write them again in web/:\n${WRITE_COMMAND}`,
  );
});
