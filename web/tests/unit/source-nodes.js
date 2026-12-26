/* The syntax trees of the page's sources, for the tests that read them. */

import { parseSync } from "vite";

/* Every node of a source `{ file, text }`, with its parent in `parent`. */
export function nodesOf({ file, text }) {
  const { program, errors } = parseSync(file, text);
  if (errors.length) throw new Error(`${file}: ${errors[0].message}`);
  const nodes = [];
  const visit = (value, parent) => {
    if (Array.isArray(value)) {
      value.forEach((entry) => visit(entry, parent));
    } else if (value && typeof value.type === "string") {
      const children = Object.values(value);
      value.parent = parent;
      nodes.push(value);
      children.forEach((child) => visit(child, value));
    }
  };
  visit(program, null);
  return nodes;
}
