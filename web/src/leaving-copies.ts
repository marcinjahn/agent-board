/* Inert copies of the parts that have left a list. Each fades where its part was seen, while the
   list closes in the layout at once. */

import { cssMilliseconds, cssValue } from "./css-values.ts";

/* A part as it was drawn, told before the change that may take it away. */
export type Drawn = {
  element: HTMLElement;
  /* Its ancestors inside its area, the nearest first, by which the style sheets dress it. */
  within: readonly Element[];
  box: DOMRect;
};

type Copy = {
  key: string;
  area: string;
  layer: HTMLElement;
  fallback: ReturnType<typeof setTimeout>;
};

/* What would make a copy be taken for the part it shows, or move the marks of a movement along. */
const DROPPED = [
  "id",
  "name",
  "for",
  "data-item",
  "data-landed",
  "data-fading",
  "data-arrived",
  "data-gliding",
  "data-changed",
  "data-grew",
];

/* How long past its animation a copy may stay, where the animation does not run. */
const FALLBACK_AFTER = 2000;

const copies = new Set<Copy>();

export function isInCopy(element: Element): boolean {
  return element.closest(".leaving") !== null;
}

/* Removes at once every copy that `stays` does not ask for. */
export function dropCopies(
  stays: (key: string, area: string) => boolean = () => false,
): void {
  for (const copy of copies) if (!stays(copy.key, copy.area)) drop(copy);
}

function drop(copy: Copy): void {
  clearTimeout(copy.fallback);
  copy.layer.remove();
  copies.delete(copy);
}

/* Fades a copy of `drawn` inside `home`, the element of its area, so that it scrolls with it. */
export function fadeCopy(
  key: string,
  area: string,
  home: HTMLElement,
  drawn: Drawn,
): void {
  const { box } = drawn;
  const shown = drawn.element.cloneNode(true) as HTMLElement;
  Object.assign(shown.style, {
    boxSizing: "border-box",
    width: `${box.width}px`,
    height: `${box.height}px`,
    margin: "0",
  });
  let outermost = shown;
  for (const ancestor of drawn.within) {
    const shell = ancestor.cloneNode(false) as HTMLElement;
    /* It is to dress the copy and to take no room of its own. */
    Object.assign(shell.style, {
      position: "static",
      margin: "0",
      padding: "0",
      border: "0",
      minHeight: "0",
    });
    shell.append(outermost);
    outermost = shell;
  }
  for (const element of [outermost, ...outermost.querySelectorAll("*")])
    for (const attribute of DROPPED) element.removeAttribute(attribute);

  const moved = document.createElement("div");
  moved.style.width = `${box.width}px`;
  moved.append(outermost);
  const layer = document.createElement("div");
  layer.className = "leaving";
  layer.inert = true;
  layer.setAttribute("aria-hidden", "true");
  layer.append(moved);
  home.append(layer);

  /* A part that reached beyond its area, as a panel beside the rail does, is not cut off. */
  const room = home.getBoundingClientRect();
  if (box.left >= room.left - 1 && box.right <= room.right + 1)
    layer.style.overflowX = "clip";
  const at = shown.getBoundingClientRect();
  moved.style.left = `${box.left - at.left}px`;
  moved.style.top = `${box.top - at.top}px`;

  const duration = cssMilliseconds("--motion-leave");
  const copy: Copy = {
    key,
    area,
    layer,
    fallback: setTimeout(() => drop(copy), duration + FALLBACK_AFTER),
  };
  copies.add(copy);
  const fade = moved.animate(
    [
      { opacity: 1, transform: "none" },
      { opacity: 0, transform: cssValue("--motion-leave-to") },
    ],
    { duration, easing: cssValue("--motion-leave-ease"), fill: "forwards" },
  );
  fade.finished.then(
    () => drop(copy),
    () => drop(copy),
  );
}
