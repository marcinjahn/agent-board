import fs from "node:fs";
import path from "node:path";

import type { Plugin } from "vite";

const NAME = "virtual:extra-views";
const RESOLVED = `\0${NAME}`;

/* Gives the page the view modules of one more directory, which a test names to try a view that the
   board does not ship. Without a directory the list is empty. */
export function extraViews(directory: string | undefined): Plugin {
  return {
    name: "extra-views",
    resolveId: (id) => (id === NAME ? RESOLVED : undefined),
    load: (id) => (id === RESOLVED ? listOf(directory) : undefined),
  };
}

function listOf(directory: string | undefined): string {
  const files = directory
    ? fs
        .readdirSync(directory)
        .filter((file) => /\.[jt]s$/.test(file) && !file.endsWith(".d.ts"))
        .sort()
        .map((file) => path.resolve(directory, file))
    : [];
  const imports = files.map(
    (file, index) => `import view${index} from ${JSON.stringify(file)};\n`,
  );
  const names = files.map((_, index) => `view${index}`);
  return `${imports.join("")}export default [${names.join(", ")}];\n`;
}
