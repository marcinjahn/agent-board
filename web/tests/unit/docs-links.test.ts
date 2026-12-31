import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { expect, test } from "vitest";

const script = fileURLToPath(
  new URL("../../../scripts/check-docs.mjs", import.meta.url),
);

test("every link of the documents into the tree resolves", () => {
  const { status, stderr } = spawnSync(process.execPath, [script], {
    encoding: "utf8",
  });

  expect(stderr).toBe("");
  expect(status).toBe(0);
});
