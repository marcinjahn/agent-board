/* Tells whether a source of the page is of the kind it no longer has: an untyped script, or one
   that puts something on the global object for other code to use. */

import { nodesOf } from "./source-nodes.js";

const UNTYPED = /\.[cm]?jsx?$/;
const GLOBALS = new Set(["window", "globalThis", "self"]);
const PUTTING = new Set([
  "Object.assign",
  "Object.defineProperty",
  "Object.defineProperties",
  "Reflect.set",
  "Reflect.defineProperty",
]);
const WRAPPERS = new Set([
  "ParenthesizedExpression",
  "TSAsExpression",
  "TSNonNullExpression",
  "TSSatisfiesExpression",
  "TSTypeAssertion",
]);

function bare(node) {
  return WRAPPERS.has(node?.type) ? bare(node.expression) : node;
}

/* The names a source declares itself, such as a `self` that stands for `this`. */
function declaredIn(nodes) {
  return new Set(
    nodes.flatMap((node) => [
      ...(node.type === "VariableDeclarator" ? [node.id.name] : []),
      ...(node.params ?? []).map((parameter) => parameter.name),
    ]),
  );
}

/**
 * What is of the old kind in the sources `{ file, text }`, as sentences.
 */
export function oldKinds(sources) {
  return sources.flatMap(faultsOf);
}

function faultsOf(source) {
  const { file } = source;
  if (UNTYPED.test(file)) return [`${file} is not TypeScript`];
  const nodes = nodesOf(source);
  const declared = declaredIn(nodes);
  const isGlobal = (node) => {
    const { type, name } = bare(node) ?? {};
    return type === "Identifier" && GLOBALS.has(name) && !declared.has(name);
  };
  const puts = (node) => {
    if (node.type === "AssignmentExpression") {
      const target = bare(node.left);
      return target.type === "MemberExpression" && isGlobal(target.object);
    }
    if (node.type !== "CallExpression") return false;
    const { object, property } = node.callee;
    return (
      PUTTING.has(`${object?.name}.${property?.name}`) &&
      isGlobal(node.arguments[0])
    );
  };
  const declares = (node) =>
    node.type === "TSGlobalDeclaration" ||
    (node.type === "TSModuleDeclaration" &&
      (node.kind === "global" || node.id.name === "global")) ||
    (node.type === "TSInterfaceDeclaration" && node.id.name === "Window");
  return [
    ...nodes.filter(puts).map(() => `${file} puts something on the global object`),
    ...nodes.filter(declares).map(() => `${file} declares a global`),
  ];
}
