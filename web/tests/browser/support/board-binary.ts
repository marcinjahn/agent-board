import fs from "node:fs";
import path from "node:path";

const REPOSITORY = path.resolve(import.meta.dirname, "../../../..");

/**
 * The board binary the suite runs. Without one the whole run ends here: an error would be told once
 * for each spec file that is collected.
 */
export function boardBinary(): string {
  const binary = path.resolve(
    process.env.BROWSER_SUITE_BINARY ??
      path.join(REPOSITORY, "target/debug/agent-board"),
  );
  try {
    fs.accessSync(binary, fs.constants.X_OK);
  } catch {
    console.error(
      `There is no board binary at ${binary}; build it with "cargo build --locked -p board-cli" or name another in BROWSER_SUITE_BINARY.`,
    );
    process.exit(1);
  }
  return binary;
}
