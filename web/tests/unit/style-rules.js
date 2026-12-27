/* How the tests read a style sheet as text. */

import assert from "node:assert";

export function withoutComments(text) {
  return text.replace(/\/\*[^]*?\*\//g, "");
}

/* Every `property: value` of a style sheet. */
export function declarations(text) {
  return [
    ...text.matchAll(/(?<=[{;]\s*)([a-z0-9-]+)\s*:\s*([^;{}]+)(?=[;}])/g),
  ].map(([, property, value]) => ({ property, value: value.trim() }));
}

/* The declarations of the first rule with this selector, which holds no nested rule. */
export function ruleOf(text, selector) {
  const start = text.indexOf(`${selector} {`);
  assert.ok(start >= 0, `there is no rule ${selector}`);
  return declarations(text.slice(start, text.indexOf("}", start) + 1));
}
