/* The page's frame: its root component in `.wrap`, and what `board.js` may ask of it. */

import { render } from "preact";

import { Page } from "./components/page.tsx";
import type { PageSnapshot } from "./components/page.tsx";

export function mountPage(): void {
  draw(null);
}

/* Brings the frame up to date before it returns. */
export function drawPage(snapshot: PageSnapshot): void {
  draw(snapshot);
}

function draw(snapshot: PageSnapshot | null): void {
  const wrap = document.querySelector(".wrap");
  if (!wrap) throw new Error("index.html has no .wrap to mount the page in");
  render(<Page snapshot={snapshot} />, wrap);
}
