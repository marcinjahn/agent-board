/* An element that a view module asks for by its attributes. */

import { createElement } from "preact";
import type { ComponentChildren } from "preact";
import { useLayoutEffect, useRef } from "preact/hooks";

import type { ViewTools } from "../views.ts";

type Props = Parameters<ViewTools["element"]>[1];

/* Those of `props` that are null or false are left out, and `text` goes before the children. Preact
   gets the event handlers alone: it would set DOM properties for the rest, where `hidden=""` means
   shown, and where a `value` takes away what the user typed whenever the row is drawn again. */
export function ModuleElement({
  tag,
  props,
  children,
}: {
  tag: string;
  props: Props | null;
  children: ComponentChildren;
}) {
  const ref = useRef<Element>(null);
  const written = useRef<{ element: Element; attributes: Map<string, string> } | null>(null);
  const { text, ...others } = props ?? {};
  const given = Object.entries(others).filter(([, value]) => value != null && value !== false);
  const handlers = Object.fromEntries(given.filter(([name]) => isHandler(name)));
  const attributes = new Map(
    given
      .filter(([name]) => !isHandler(name))
      .map(([name, value]) => [name, value === true ? "" : String(value)]),
  );
  useLayoutEffect(() => {
    const element = ref.current;
    if (!element) return;
    const before = written.current?.element === element ? written.current.attributes : null;
    for (const name of before?.keys() ?? [])
      if (!attributes.has(name)) element.removeAttribute(name);
    for (const [name, value] of attributes)
      if (before?.get(name) !== value) element.setAttribute(name, value);
    written.current = { element, attributes };
  });
  return createElement(tag, { ...handlers, ref }, text, children);
}

function isHandler(name: string): boolean {
  return name.startsWith("on");
}
