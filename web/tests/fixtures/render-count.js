/* Counts on `window.renders` the renders of the page's root, of its item rows, by their group and
   item, of the sheet of the opened row, by the item or the key of the step it shows, of the rows of
   the sessions list, by their session, of the lines of a timeline, by their text, of the diffs, by
   their file, of the parts of the usage strip, and of the sessions' figures, by their form and
   session. Components are told apart by their props, since the build shortens their names. */

import { Fragment, options } from "preact";

window.renders = {
  root: 0,
  rows: [],
  sheet: [],
  sessions: [],
  lines: [],
  diffs: [],
  strip: [],
  figures: [],
};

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

/* The strip is the component with these two; its accounts are the part that says times. */
function isStripPart(vnode) {
  if (vnode.type === Fragment) return false;
  let above = vnode.__;
  while (above && (typeof above.type === "string" || above.type === Fragment))
    above = above.__;
  return !!above && "shown" in above.props && "onOpen" in above.props;
}

/* `opened` is what the sheet is handed: nothing when it is closed. */
function shownIn(opened) {
  if (opened?.kind === "step") return opened.key;
  return opened?.entry.item?.id ?? null;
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
    window.renders.sheet.push(shownIn(props.entry));
  else if ("tab" in props && "timeLabels" in props)
    window.renders.sessions.push(props.tab.id);
  // A line hands its row on to plain functions, which are not classes.
  else if (props.row?.clock !== undefined && vnode.type.prototype?.render)
    window.renders.lines.push(props.row.text);
  else if ("path" in props && "text" in props)
    window.renders.diffs.push(props.path);
  else if (isStripPart(vnode))
    window.renders.strip.push("timeLabels" in props ? "accounts" : "machine");
  else if ("sid" in props && "ended" in props)
    window.renders.figures.push(`${props.form ?? "head"} ${props.sid}`);
  beforeRender?.(vnode);
};
