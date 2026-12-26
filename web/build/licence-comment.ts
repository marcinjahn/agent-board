import fs from "node:fs";
import { createRequire } from "node:module";
import path from "node:path";

const require = createRequire(import.meta.url);

/* The licence of an installed package as a comment, for a package whose script carries none. */
export function licenceComment(name: string): string {
  const directory = path.dirname(require.resolve(`${name}/package.json`));
  const licence = fs.readFileSync(path.join(directory, "LICENSE"), "utf8");
  return `/*!\n${name}\n\n${licence.trim()}\n*/`;
}
