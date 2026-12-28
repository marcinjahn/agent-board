/* Counts on `window.renders` the renders of the page's root, of its item rows, by their group and
   item, of the sheet of the opened row, by the item it shows, and of the rows of the sessions list,
   by their session. Components are told apart by their props, since the build shortens their
   names. */

import { options } from "preact";

window.renders = { root: 0, rows: [], sheet: [], sessions: [] };

/* `__r` is what the built Preact calls before a component renders, and `__` is its name for a
   vnode's parent. */
const beforeRender = options.__r;

function componentAbove(vnode) {
  let above = vnode.__;
  while (typeof above.type === "string") above = above.__;
  return above;
}

/* The key of the group of items that the row stands in. */
function groupOf(vnode) {
  let above = componentAbove(vnode);
  while (!above.props.part) above = componentAbove(above);
  return above.props.part.key;
}

options.__r = (vnode) => {
  const { props } = vnode;
  // The root hands all its props on to its columns, whatever plain elements stand between them.
  if ("onStart" in props && !("onStart" in componentAbove(vnode).props))
    window.renders.root += 1;
  // A row hands its props on to the component that draws it, which is not counted again.
  else if (
    "entry" in props &&
    "pointedAt" in props &&
    componentAbove(vnode).props.entry !== props.entry
  )
    window.renders.rows.push({
      group: groupOf(vnode),
      id: props.entry.item?.id,
    });
  else if ("entry" in props && "onClose" in props)
    window.renders.sheet.push(props.entry?.entry.item?.id ?? null);
  else if ("tab" in props && "timeLabels" in props)
    window.renders.sessions.push(props.tab.id);
  beforeRender?.(vnode);
};
