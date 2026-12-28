/* Counts on `window.renders` the renders of the page's root, of its item rows, by their group and
   item, and of the rows of the sessions list, by their session. Components are told apart by their
   props, since the build shortens their names. */

import { options } from "preact";

window.renders = { root: 0, rows: [], sessions: [] };

/* `__r` is what the built Preact calls before a component renders, and `__` is its name for a
   vnode's parent. */
const beforeRender = options.__r;

function componentAbove(vnode) {
  let above = vnode.__;
  while (typeof above.type === "string") above = above.__;
  return above;
}

options.__r = (vnode) => {
  const { props } = vnode;
  // The root hands all its props on to its columns, whatever plain elements stand between them.
  if ("onStart" in props && !("onStart" in componentAbove(vnode).props))
    window.renders.root += 1;
  else if ("entry" in props && typeof props.group === "string")
    window.renders.rows.push({ group: props.group, id: props.entry.item?.id });
  else if ("tab" in props && "timeLabels" in props)
    window.renders.sessions.push(props.tab.id);
  beforeRender?.(vnode);
};
