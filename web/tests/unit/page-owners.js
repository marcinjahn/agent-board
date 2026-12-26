/* Tells from the sources who writes which element of the page: a component, or the page script
   for the elements that are handed over to it. */

import { parseSync } from "vite";

/* What takes an element's content, or a way to it, rather than its attributes. */
const CONTENT = new Set([
  "after",
  "append",
  "appendChild",
  "before",
  "childNodes",
  "children",
  "firstChild",
  "firstElementChild",
  "innerHTML",
  "innerText",
  "insertAdjacentElement",
  "insertAdjacentHTML",
  "insertBefore",
  "lastChild",
  "lastElementChild",
  "outerHTML",
  "prepend",
  "remove",
  "removeChild",
  "replaceChild",
  "replaceChildren",
  "replaceWith",
  "textContent",
]);

const SELECTING = new Set(["querySelector", "querySelectorAll"]);
const COLLECTING = new Set([
  "getElementsByClassName",
  "getElementsByName",
  "getElementsByTagName",
]);

/* Every node of a source, with its parent in `parent`. */
function nodesOf({ file, text }) {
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

function isConstant(attribute) {
  if (attribute.type !== "JSXAttribute") return false;
  const { value } = attribute;
  return (
    value === null ||
    value.type === "Literal" ||
    value.expression?.type === "Literal"
  );
}

function elementOf(node, file) {
  const { name, attributes } = node.openingElement;
  const named = (wanted) =>
    attributes.find((attribute) => attribute.name?.name === wanted);
  const component = name.type !== "JSXIdentifier" || /^[A-Z]/.test(name.name);
  const lends = name.name === "HandedOver";
  return {
    node,
    file,
    component,
    lends,
    tag: lends ? textsOf(named("as"))[0] : name.name,
    ids: textsOf(named("id")),
    classes: textsOf(named("class") ?? named("className")).flatMap((text) =>
      text.split(/\s+/).filter(Boolean),
    ),
    attributes: attributes.map((attribute) => attribute.name?.name ?? "..."),
    changing: attributes
      .filter((attribute) => !isConstant(attribute))
      .map((attribute) => attribute.name?.name ?? "..."),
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

/* The functions that only give what a selector finds in the document, such as `wrap()`. */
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
 * Every place where an element of the page has a second owner, as sentences. A source is
 * `{ file, text }`; `components` are those that render the page, `mount` the one of them that
 * mounts it in `.wrap`. The four lists are those of `components/handed-over.tsx`.
 */
export function secondOwners({
  script,
  components,
  mount,
  handedOver,
  attributesHandedOver,
  frameAttributes,
  mountPoints = [],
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
  const lent = rendered.filter((element) => element.lends);
  const isLent = (element) =>
    lent.some(
      ({ node }) =>
        node === element.node || ancestorsOf(element.node).includes(node),
    );
  const wrap = {
    node: null,
    file: "index.html",
    tag: "div",
    ids: [],
    classes: ["wrap"],
    attributes: ["class", "data-arrangement", "data-view"],
    changing: [],
  };
  const elements = [
    wrap,
    /* A component that is given an id renders the element of that id. */
    ...rendered.filter(
      (element) =>
        !element.component || element.lends || element.ids.length > 0,
    ),
  ];
  const lendsAttributes = (element) =>
    element.classes.some((name) => attributesHandedOver.includes(`.${name}`));
  const found = (selector) =>
    elements.filter((element) =>
      compoundsOf(selector).some((compound) => fits(element, compound)),
    );

  for (const id of handedOver)
    if (lent.filter((element) => element.ids.includes(id)).length !== 1)
      faults.push(`#${id} is handed over, but not rendered once as such`);
  for (const selector of attributesHandedOver)
    if (!found(selector).length)
      faults.push(`${selector} is handed over, but rendered by no component`);

  for (const element of rendered) {
    const name = `<${element.node.openingElement.name.name}> of ${element.file}`;
    for (const id of element.ids) {
      if (element.lends && !handedOver.includes(id))
        faults.push(`${name} hands over #${id}, which is not on the list`);
      if (!element.lends && handedOver.includes(id))
        faults.push(`${name} renders #${id}, which is handed over`);
    }
    if (isLent(element)) {
      if (element.component && !element.lends)
        faults.push(`${name} stands within an element handed over`);
      for (const attribute of element.changing)
        faults.push(`${name} changes ${attribute} of an element handed over`);
      for (const child of element.node.children)
        if (
          child.type === "JSXSpreadChild" ||
          (child.type === "JSXExpressionContainer" &&
            !["Literal", "JSXEmptyExpression"].includes(child.expression.type))
        )
          faults.push(`${name} changes the content of an element handed over`);
    } else if (!element.component && lendsAttributes(element)) {
      for (const attribute of element.changing)
        faults.push(
          `${name} changes ${attribute} of an element whose attributes are handed over`,
        );
    }
  }

  for (const selector of mountPoints)
    if (found(selector).length)
      faults.push(`${selector} is a mount point, but rendered by a component`);

  for (const { file, nodes } of sources)
    for (const { node, ids, selectors } of lookupsIn(nodes)) {
      const asked = selectors ?? ids?.map((id) => `#${id}`);
      if (!asked) {
        faults.push(`${file} looks up an element that its source does not tell`);
        continue;
      }
      for (const selector of asked)
        for (const element of found(selector)) {
          const mounts = file === mount && element === wrap;
          const taken = mounts
            ? !onlyHandedOn(node, nodes)
            : isLent(element) || lendsAttributes(element);
          if (taken)
            faults.push(`${file} reaches ${selector}, which is handed over`);
        }
    }

  const nodes = nodesOf(script);
  const lookups = lookupsIn(nodes);
  const asking = new Set(lookups.map(({ node }) => node.arguments[0]));
  const texts = new Set(
    nodes
      .filter((node) => isText(node) && !asking.has(node))
      .map((node) => node.value),
  );
  for (const selector of mountPoints) {
    const made = nodes.filter((node) => isMadeBy(node, selector));
    if (!made.length)
      faults.push(`${selector} is a mount point, but ${script.file} does not make it`);
    for (const node of made)
      if (node.arguments.length > 2 || node.arguments[1].properties.length > 1)
        faults.push(`${script.file} fills ${selector}, which a component renders into`);
  }
  for (const { selectors } of lookups)
    for (const selector of selectors ?? [])
      if (mountPoints.includes(selector))
        faults.push(`${script.file} reaches ${selector}, which a component renders into`);
  const owned = (selector) =>
    found(selector).filter((element) => !isLent(element));
  for (const { node, ids, selectors } of lookups) {
    for (const id of ids ?? []) {
      if (owned(`#${id}`).length)
        faults.push(`${script.file} reaches #${id}, which a component owns`);
      else if (
        !found(`#${id}`).length &&
        isText(node.arguments[0]) &&
        !texts.has(id)
      )
        faults.push(`${script.file} reaches #${id}, which it does not make`);
    }
    if (selectors === null)
      faults.push(
        `${script.file} looks up an element that its source does not tell`,
      );
    for (const selector of selectors ?? [])
      for (const element of owned(selector)) {
        if (element === wrap) {
          for (const name of namedOfWrap(node, nodes, frameAttributes))
            faults.push(
              `${script.file} reaches ${name} of ${selector}, which the frame owns`,
            );
          if (node.parent.type === "VariableDeclarator")
            faults.push(
              `${script.file} keeps ${selector} in a variable, which hides what it does there`,
            );
        }
        if (!lendsAttributes(element))
          faults.push(
            `${script.file} reaches ${selector}, which a component owns`,
          );
        else if (
          node.parent.type === "MemberExpression" &&
          node.parent.object === node &&
          CONTENT.has(node.parent.property.name)
        )
          faults.push(
            `${script.file} reaches the content of ${selector}, which a component owns`,
          );
      }
  }
  /* An id given in a record reaches the lookup by way of a variable; one given to h() makes a
     second element of that id. */
  for (const node of nodes)
    if (
      node.type === "Property" &&
      node.key.name === "id" &&
      isText(node.value) &&
      owned(`#${node.value.value}`).length
    )
      faults.push(
        `${script.file} names #${node.value.value} in a record, which a component owns`,
      );
  return faults;
}

/* Whether `node` is the call of `h()` that makes an element of the class `selector` names. */
function isMadeBy(node, selector) {
  return (
    node.type === "CallExpression" &&
    node.callee.name === "h" &&
    !!node.arguments[1]?.properties?.some(
      (property) =>
        property.key.name === "class" && `.${property.value.value}` === selector,
    )
  );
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
