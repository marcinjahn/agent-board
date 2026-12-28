/* The one writer of what tells how the page looks: data-theme and data-corners on <html>, and the
   colour of the browser's bars. The script of index.html sets the two attributes before this runs. */

import { shownScheme } from "./rules/appearance.ts";
import type { Corners, Scheme, Theme } from "./rules/appearance.ts";
import * as Appearance from "./stores/appearance.ts";

interface Bar {
  meta: HTMLMetaElement;
  scheme: Scheme;
  /* The ground of its scheme, as index.html has it. */
  ground: string;
}

let held: Scheme | null = null;
let bars: Bar[] | null = null;

/* Read once, before anything is written over them. */
function barsOfPage(): Bar[] {
  return (bars ??= Array.from(
    document.querySelectorAll<HTMLMetaElement>('meta[name="theme-color"]'),
    (meta) => ({
      meta,
      scheme: meta.media.includes("dark") ? "dark" : "light",
      ground: meta.content,
    }),
  ));
}

function colourBars(): void {
  const all = barsOfPage();
  const chosen = all.find(({ scheme }) => scheme === Appearance.theme.value);
  for (const { meta, ground } of all)
    meta.content = (chosen ?? { ground }).ground;
}

export function applyAppearance(): void {
  const root = document.documentElement;
  const scheme = shownScheme(Appearance.theme.value, held);
  if (scheme) root.setAttribute("data-theme", scheme);
  else root.removeAttribute("data-theme");
  root.setAttribute("data-corners", Appearance.corners.value);
  colourBars();
}

export function chooseTheme(theme: Theme): void {
  Appearance.rememberTheme(theme);
  applyAppearance();
}

export function chooseCorners(corners: Corners): void {
  Appearance.rememberCorners(corners);
  applyAppearance();
}

export function holdScheme(scheme: Scheme): void {
  held = scheme;
  applyAppearance();
}

export function freeScheme(): void {
  held = null;
  applyAppearance();
}
