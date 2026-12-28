/* Tells from the sources which module reaches an element of the page that it does not own. The
   components own what they render, the frame what it writes on `.wrap`. What a module finds by an
   id it works out as it runs, as `restoreFocus()` does, the sources do not tell, and it goes
   unchecked. */

import { nodesOf } from "./source-nodes.js";

const SELECTING = new Set(["querySelector", "querySelectorAll"]);
const COLLECTING = new Set([
  "getElementsByClassName",
  "getElementsByName",
  "getElementsByTagName",
]);

function ancestorsOf(node) {
  const ancestors = [];
  for (let at = node?.parent; at; at = at.parent) ancestors.push(at);
  return ancestors;
}

function isText(node) {
  return node?.type === "Literal" && typeof node.value === "string";
}

/* ---------- selectors ---------- */

/* The last compound of each selector of a list: what the elements it finds are like. */
function compoundsOf(selectors) {
  const plain = selectors.replace(/:[\w-]+(?:\([^()]*\))?/g, "");
  return (plain.match(/(?:\[[^\]]*\]|[^,[])+/g) ?? [])
    .map((selector) => selector.trim().match(/(?:\[[^\]]*\]|[^\s>+~[])*$/)[0])
    .map((compound) => {
      const bare = compound.replace(/\[[^\]]*\]/g, "");
      return {
        tag: bare.match(/^[a-z][\w-]*/i)?.[0] ?? null,
        ids: [...bare.matchAll(/#([\w-]+)/g)].map(([, id]) => id),
        classes: [...bare.matchAll(/\.([\w-]+)/g)].map(([, name]) => name),
        attributes: [...compound.matchAll(/\[([\w-]+)/g)].map(
          ([, name]) => name,
        ),
      };
    });
}

function fits(element, compound) {
  return (
    (!compound.tag || compound.tag === element.tag) &&
    compound.ids.every((id) => element.ids.includes(id)) &&
    compound.classes.every((name) => element.classes.includes(name)) &&
    compound.attributes.every((name) => element.attributes.includes(name))
  );
}

/* ---------- what the components render ---------- */

/* The texts an attribute can have; of one that is worked out, those it is made of. */
function textsOf(attribute) {
  const texts = [];
  const visit = (value) => {
    if (Array.isArray(value)) value.forEach(visit);
    else if (isText(value)) texts.push(value.value);
    else if (value?.type === "TemplateElement") texts.push(value.value.cooked);
    else if (value && typeof value.type === "string")
      Object.entries(value).forEach(
        ([key, child]) => key !== "parent" && visit(child),
      );
  };
  visit(attribute?.value);
  return texts;
}

function elementOf(node, file) {
  const { name, attributes } = node.openingElement;
  const named = (wanted) =>
    attributes.find((attribute) => attribute.name?.name === wanted);
  const component = name.type !== "JSXIdentifier" || /^[A-Z]/.test(name.name);
  return {
    node,
    file,
    component,
    tag: name.name,
    ids: textsOf(named("id")),
    classes: textsOf(named("class") ?? named("className")).flatMap((text) =>
      text.split(/\s+/).filter(Boolean),
    ),
    attributes: attributes.map((attribute) => attribute.name?.name ?? "..."),
  };
}

/* ---------- how a script reaches elements ---------- */

/* What `node` can be: itself when it is a text, or each text of the list whose elements a function
   gets that has it as a parameter. Null when the source does not tell. */
function valuesOf(node) {
  if (isText(node)) return [node.value];
  if (node?.type !== "Identifier") return null;
  const owner = ancestorsOf(node).find((ancestor) =>
    ancestor.params?.some((parameter) => parameter.name === node.name),
  );
  const list = owner?.parent?.callee?.object;
  return list?.type === "ArrayExpression" && list.elements.every(isText)
    ? list.elements.map((element) => element.value)
    : null;
}

/* The functions that only give what a selector finds in the document. */
function shortcutsOf(nodes) {
  const shortcuts = new Map();
  for (const node of nodes) {
    const statements = node.type === "FunctionDeclaration" && node.body.body;
    const call = statements?.length === 1 && statements[0].argument;
    if (
      call?.type === "CallExpression" &&
      call.callee.object?.name === "document" &&
      SELECTING.has(call.callee.property.name) &&
      isText(call.arguments[0])
    )
      shortcuts.set(node.id.name, call.arguments[0].value);
  }
  return shortcuts;
}

/* Each place where a script looks elements up in the page: `ids` or `selectors` it asks for, null
   where the source does not tell them. */
function lookupsIn(nodes) {
  const shortcuts = shortcutsOf(nodes);
  const ofWholePage = (object) =>
    object.name === "document" ||
    (object.object?.name === "document" &&
      ["body", "documentElement"].includes(object.property.name)) ||
    shortcuts.has(object.callee?.name);
  const lookups = [];
  for (const node of nodes) {
    if (node.type !== "CallExpression") continue;
    const { callee } = node;
    const [asked] = node.arguments;
    const method = callee.property?.name;
    if (callee.name === "$" || method === "getElementById") {
      lookups.push({ node, ids: valuesOf(asked) });
    } else if (shortcuts.has(callee.name)) {
      lookups.push({ node, selectors: [shortcuts.get(callee.name)] });
    } else if (SELECTING.has(method) || method === "closest") {
      const selectors = valuesOf(asked);
      if (method !== "closest" && ofWholePage(callee.object))
        lookups.push({ node, selectors });
      else if (selectors)
        /* Within an element, or up from one: a mere tag or attribute says nothing of the page. */
        lookups.push({
          node,
          selectors: selectors.filter((selector) =>
            (method === "closest" ? /[#.]/ : /#/).test(selector),
          ),
        });
    } else if (COLLECTING.has(method)) {
      lookups.push({ node, selectors: null });
    }
  }
  return lookups;
}

/* What of `.wrap` the statement around `lookup` names of `attributes`, as a text or in `dataset`. */
function namedOfWrap(lookup, nodes, attributes) {
  const ancestors = ancestorsOf(lookup);
  const statement = ancestors.find(({ type }) =>
    /(Statement|Declaration)$/.test(type),
  );
  const names = nodes
    .filter((node) => ancestorsOf(node).includes(statement))
    .map((node) =>
      isText(node)
        ? node.value
        : node.type === "MemberExpression" &&
            node.object.property?.name === "dataset"
          ? `data-${node.property.name?.replace(/[A-Z]/g, (letter) => `-${letter.toLowerCase()}`)}`
          : null,
    );
  return attributes.filter((attribute) =>
    names.some((name) => name?.split(/\s+/).includes(attribute)),
  );
}

/* ---------- the check ---------- */

/**
 * Every place where a module reaches an element it does not own, as sentences. A source is
 * `{ file, text }`; `components` are those that render the page, `mount` the one of them that
 * mounts it in `.wrap`, and `modules` all other sources. `frame` is the module that alone reaches
 * `frameAttributes` of `.wrap`. `written` are the elements that index.html writes itself and no
 * component renders. `asks` names, by file, the selectors with which a module finds an element of a
 * component to read, focus or move it, or one of `written`.
 */
export function secondOwners({
  modules,
  components,
  mount,
  frame,
  frameAttributes,
  written = [],
  asks = {},
}) {
  const faults = [];
  const sources = components.map((source) => ({
    file: source.file,
    nodes: nodesOf(source),
  }));
  const rendered = sources.flatMap(({ file, nodes }) =>
    nodes
      .filter((node) => node.type === "JSXElement")
      .map((node) => elementOf(node, file)),
  );
  const wrap = {
    node: null,
    file: "index.html",
    tag: "div",
    ids: [],
    classes: ["wrap"],
    attributes: ["class", "data-arrangement", "data-view"],
  };
  const elements = [
    wrap,
    ...written.map((element) => ({
      node: null,
      file: "index.html",
      ids: [],
      classes: [],
      ...element,
    })),
    /* A component that is given an id renders the element of that id. */
    ...rendered.filter(
      (element) => !element.component || element.ids.length > 0,
    ),
  ];
  const found = (selector) =>
    elements.filter((element) =>
      compoundsOf(selector).some((compound) => fits(element, compound)),
    );

  for (const { file, nodes } of sources)
    for (const { node, ids, selectors } of lookupsIn(nodes)) {
      const asked = selectors ?? ids?.map((id) => `#${id}`);
      if (!asked) {
        faults.push(
          `${file} looks up an element that its source does not tell`,
        );
        continue;
      }
      for (const selector of asked)
        if (found(selector).includes(wrap))
          if (file !== mount || !onlyHandedOn(node, nodes))
            faults.push(`${file} reaches ${selector}, which the frame owns`);
    }

  const askedFor = new Set();
  for (const module of modules) faults.push(...faultsOfModule(module));
  for (const [file, selectors] of Object.entries(asks))
    for (const selector of selectors)
      if (!askedFor.has(`${file} ${selector}`))
        faults.push(`${file} is let ask for ${selector}, which it does not`);
  return faults;

  function faultsOfModule(module) {
    const faults = [];
    const { file } = module;
    const nodes = nodesOf(module);
    const lookups = lookupsIn(nodes);
    const asking = new Set(lookups.map(({ node }) => node.arguments[0]));
    const texts = new Set(
      nodes
        .filter((node) => isText(node) && !asking.has(node))
        .map((node) => node.value),
    );
    const isAsked = (selector) => {
      if (!asks[file]?.includes(selector)) return false;
      askedFor.add(`${file} ${selector}`);
      return true;
    };
    for (const { node, ids, selectors } of lookups) {
      for (const id of ids ?? []) {
        if (found(`#${id}`).length) {
          if (!isAsked(`#${id}`))
            faults.push(`${file} reaches #${id}, which a component owns`);
        } else if (isText(node.arguments[0]) && !texts.has(id))
          faults.push(`${file} reaches #${id}, which it does not make`);
      }
      if (selectors === null)
        faults.push(
          `${file} looks up an element that its source does not tell`,
        );
      for (const selector of selectors ?? [])
        for (const element of found(selector)) {
          if (element !== wrap) {
            const owner =
              element.file === "index.html"
                ? "index.html writes"
                : "a component owns";
            if (!isAsked(selector))
              faults.push(`${file} reaches ${selector}, which ${owner}`);
          } else if (file !== frame) {
            const framed = namedOfWrap(node, nodes, frameAttributes);
            for (const name of framed)
              faults.push(
                `${file} reaches ${name} of ${selector}, which the frame owns`,
              );
            if (!framed.length)
              faults.push(
                `${file} reaches ${selector}, which a component owns`,
              );
          }
        }
    }
    /* An id given in a record reaches the lookup by way of a variable. */
    for (const node of nodes)
      if (
        node.type === "Property" &&
        node.key.name === "id" &&
        isText(node.value) &&
        found(`#${node.value.value}`).length &&
        !isAsked(`#${node.value.value}`)
      )
        faults.push(
          `${file} names #${node.value.value} in a record, which a component owns`,
        );
    return faults;
  }
}

/* Whether what `lookup` finds is kept in a variable of which no property is used. */
function onlyHandedOn(lookup, nodes) {
  const name =
    lookup.parent.type === "VariableDeclarator" && lookup.parent.id.name;
  return (
    !!name &&
    !nodes.some(
      (node) => node.type === "MemberExpression" && node.object.name === name,
    )
  );
}
