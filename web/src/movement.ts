/* The movements a redraw of the page brings: what comes fades in, what goes fades out, what is
   pushed aside or has room made glides to its new place, and a changed mark or count shows that it
   changed. The layout is final at once; only what is drawn follows, by transforms and opacity. */

import { cssMilliseconds, cssValue } from "./css-values.ts";
import { dropCopies, fadeCopy, isInCopy } from "./leaving-copies.ts";
import type { Drawn } from "./leaving-copies.ts";
import { newsOf } from "./rules/arrivals.ts";
import type { Block, Drawing, News, Sign } from "./rules/arrivals.ts";
import * as BoardStore from "./stores/board.ts";
import * as DeploysStore from "./stores/deploys.ts";
import * as DrawingStore from "./stores/drawing.ts";
import * as LayoutStore from "./stores/layout.ts";
import * as SelectionStore from "./stores/selection.ts";

/* What the reader chose to see, apart from what shows in the elements themselves. */
type Choices = { page: string; sessions: string };

type Place = Drawn & {
  /* Whether it comes in and goes out by itself. */
  isPart: boolean;
  /* The heading of a group, which may go while the rows of the group move on. */
  head: Drawn | null;
};

/* What comes and goes visibly; the other blocks only glide. */
const PARTS =
  ".grouped-rows > li, .rail-session, .grouped, .folded-end, .warnings-line, .note, .window-notice, #pause-all-report";

type Reading = Drawing & {
  areaElements: ReadonlyMap<string, HTMLElement>;
  /* The blocks that have a box, by their keys and in the order of the document. */
  places: ReadonlyMap<string, Place>;
  signElements: ReadonlyMap<string, HTMLElement>;
};

type Offset = { x: number; y: number };

const glides = new Set<Animation>();
const entries = new Set<Animation>();
/* What each element's attribute of a movement was set for last. */
const marked = new WeakMap<Element, Map<string, Animation[]>>();

let drawnChoices: Choices | null = null;
let changing = false;

/* Makes `change` to the page and plays what it brought. Only the outermost of nested calls does. */
export function inMotion(change: () => void): void {
  if (changing) {
    change();
    return;
  }
  if (!matchMedia("(prefers-reduced-motion: no-preference)").matches) {
    drawnChoices = null;
    dropCopies();
    change();
    return;
  }
  changing = true;
  try {
    changeAndPlay(change);
  } finally {
    changing = false;
  }
}

/* Runs `read` with the page as it is laid out, without what running movements put beside it: a
   place read from a box on its way would make the page scroll after it. */
export function atRest(read: () => void): void {
  withEnded([...glides, ...entries], read);
}

function changeAndPlay(change: () => void): void {
  /* What comes in is read where it will stand, what glides where it is seen. */
  withEnded([...entries], () => {
    const chosen = drawnChoices?.page;
    const before = readPage(drawnChoices);
    /* The new movements start where these have brought the blocks. */
    for (const glide of glides) glide.cancel();
    glides.clear();
    change();
    drawnChoices = choicesNow();
    const after = readPage(drawnChoices);
    const news = newsOf(before, after);
    /* A copy stays only while its area does and its part has not come back. */
    if (drawnChoices.page !== chosen) dropCopies();
    else
      dropCopies((key, area) => news.known.has(area) && !after.places.has(key));
    const faded = playLeaving(before, after, news);
    /* What closes up waits for what goes. */
    const delay = faded ? cssMilliseconds("--motion-follow-delay") : 0;
    playBlocks(before, after, news, delay);
    playSigns(after, news);
  });
}

/* Their clocks are put back before anything else runs, so that none of them ends by this. */
function withEnded(animations: Animation[], run: () => void): void {
  const resume = animations.map((animation) => {
    const time = animation.currentTime;
    animation.currentTime =
      animation.effect?.getComputedTiming().endTime ?? time;
    return () => {
      animation.currentTime = time;
    };
  });
  try {
    run();
  } finally {
    for (const restore of resume) restore();
  }
}

/* ---------- reading ---------- */

function choicesNow(): Choices {
  const frame = [
    BoardStore.phase.value,
    LayoutStore.arrangement.value,
    innerWidth,
    LayoutStore.shown.value,
    LayoutStore.sessionsWidth.value,
    LayoutStore.overviewWidth.value,
  ];
  return {
    page: JSON.stringify([
      frame,
      SelectionStore.sid.value,
      SelectionStore.place.value,
      DrawingStore.lists.value?.shownAs,
      SelectionStore.query.value,
      SelectionStore.finishedWhole.value,
      DeploysStore.answer.value !== null,
      DeploysStore.deployedWhole.value,
    ]),
    /* The list of the sessions stays as it is through a switch of session or place. */
    sessions: JSON.stringify([frame, SelectionStore.showEnded.value]),
  };
}

function hasBox(element: Element): boolean {
  return element.getClientRects().length > 0;
}

function nearest<Found>(
  found: ReadonlyMap<Element, Found>,
  element: Element | null,
): Found | undefined {
  for (let at = element; at; at = at.parentElement) {
    const value = found.get(at);
    if (value !== undefined) return value;
  }
  return undefined;
}

/* Without the digits, so that a time or a number that moves on does not make another of it. */
function wordsOf(element: Element): string {
  return (element.textContent ?? "").replace(/\d+/g, "#");
}

function nameOf(block: HTMLElement): string {
  const row = block.querySelector(":scope > .grouped-row");
  const id = block.id || row?.id || block.dataset.view;
  if (id) return id;
  if (block.matches("li, .note, .warnings-line, .window-notice"))
    return wordsOf(block.querySelector(".grouped-title") ?? block);
  return block.className;
}

/* `choices` are those the page was drawn with; null where that is not known. */
function readPage(choices: Choices | null): Reading {
  const areas = new Map<string, string>();
  const areaKeys = new Map<Element, string>();
  const areaElements = new Map<string, HTMLElement>();
  for (const area of document.querySelectorAll<HTMLElement>(
    "#app, #main-scroll, #main-items, #main-initiative, #deploys-place, #sessions, #tabs, #sessions-rail, #places-row, #phone-bar, .custom-view, section.plan",
  )) {
    if (isInCopy(area)) continue;
    const outer = nearest(areaKeys, area.parentElement) ?? "";
    const key = area.id || outer + "/" + area.dataset.view;
    areaKeys.set(area, key);
    if (!choices || !hasBox(area)) continue;
    areaElements.set(key, area);
    const open = [...area.querySelectorAll('[aria-expanded="true"]')].map(
      (element) => element.closest("[id]")?.id,
    );
    const chosen = area.closest("#sessions") ? choices.sessions : choices.page;
    areas.set(
      key,
      JSON.stringify([chosen, open, area.getAttribute("aria-busy")]),
    );
  }

  const blocks: Block[] = [];
  const places = new Map<string, Place>();
  const blockKeys = new Map<Element, string>();
  for (const element of document.querySelectorAll<HTMLElement>(
    ".grouped, .folded-end, .grouped-rows > li, .rail-session, .warnings-line, .note, .window-notice, .plan-head, .view-line, .pause-all, #pause-all-question, #pause-all-report, #deploys-hub, .empty",
  )) {
    const area = nearest(areaKeys, element);
    if (area === undefined || !hasBox(element) || isInCopy(element)) continue;
    let key = area + "|" + nameOf(element);
    while (places.has(key)) key += "+";
    const holder = element.parentElement?.closest(
      "[aria-labelledby], .grouped, .folded-end",
    );
    blocks.push({
      key,
      area,
      group: holder?.getAttribute("aria-labelledby") ?? holder?.id ?? null,
    });
    const within: Element[] = [];
    for (
      let at = element.parentElement;
      at && !areaKeys.has(at);
      at = at.parentElement
    )
      within.push(at);
    const head = element.querySelector<HTMLElement>(":scope > .grouped-head");
    places.set(key, {
      element,
      within,
      box: element.getBoundingClientRect(),
      isPart: element.matches(PARTS),
      head: head && {
        element: head,
        within: [element, ...within],
        box: head.getBoundingClientRect(),
      },
    });
    blockKeys.set(element, key);
  }

  const signs: Sign[] = [];
  const signElements = new Map<string, HTMLElement>();
  for (const element of document.querySelectorAll<HTMLElement>(
    ".grouped-mark, .count, .grouped-number, .plan-count",
  )) {
    const area = nearest(areaKeys, element);
    if (area === undefined || !hasBox(element) || isInCopy(element)) continue;
    const isMark = element.matches(".grouped-mark");
    const holder = element.closest("[id]")?.id;
    let key = `${area}|${holder}|${isMark ? "mark" : "count"}`;
    while (signElements.has(key)) key += "+";
    const text = element.textContent ?? "";
    signs.push({
      key,
      area,
      owner: nearest(blockKeys, element) ?? area,
      value: isMark ? element.innerHTML : text,
      tone: isMark ? element.className : undefined,
      counted:
        isMark || element.matches(".plan-count") ? null : parseInt(text, 10),
    });
    signElements.set(key, element);
  }

  return { areas, blocks, signs, areaElements, places, signElements };
}

/* ---------- playing ---------- */

/* Sets `attribute` on the element for as long as the animations run, so that the style sheets can
   dress it for them. */
function mark(
  element: Element,
  attribute: string,
  value: string,
  animations: Animation[],
): void {
  element.setAttribute(attribute, value);
  const held = marked.get(element) ?? new Map<string, Animation[]>();
  marked.set(element, held.set(attribute, animations));
  void Promise.allSettled(animations.map(({ finished }) => finished)).then(
    () => {
      if (held.get(attribute) === animations)
        element.removeAttribute(attribute);
    },
  );
}

function track(running: Set<Animation>, animation: Animation): Animation {
  running.add(animation);
  const forget = () => running.delete(animation);
  animation.finished.then(forget, forget);
  return animation;
}

/* Says whether anything fades out. */
function playLeaving(before: Reading, after: Reading, news: News): boolean {
  const covered = new Map<Element, true>();
  const stayed = [...before.places]
    .filter(([key]) => after.places.has(key))
    .map(([, { element }]) => element);
  let faded = false;
  /* In the order of the document, so that a group comes before what it holds. */
  for (const { key, area } of before.blocks) {
    if (!news.left.has(key)) continue;
    const place = before.places.get(key)!;
    const { element } = place;
    const home = after.areaElements.get(area);
    /* An element that is still on the page shows something else now. */
    if (!home || !place.isPart || element.isConnected) continue;
    if (nearest(covered, element.parentElement)) continue;
    /* A group whose rows move on loses only its heading. */
    const keepsRows = stayed.some((other) => element.contains(other));
    const drawn = keepsRows ? place.head : place;
    if (!drawn) continue;
    if (!keepsRows) covered.set(element, true);
    fadeCopy(key, area, home, drawn);
    faded = true;
  }
  return faded;
}

function playBlocks(
  before: Reading,
  after: Reading,
  news: News,
  delay: number,
): void {
  const shifts = new Map<Element, Offset>();
  const entered = new Map<Element, true>();
  const stayed = [...after.places]
    .filter(([key]) => before.places.has(key))
    .map(([, { element }]) => element);
  for (const { key, area } of after.blocks) {
    if (!news.known.has(area)) continue;
    const { element, box, isPart } = after.places.get(key)!;
    const old = before.places.get(key);
    const arrival = news.arrived.get(key);
    if (old) {
      const full = { x: old.box.left - box.left, y: old.box.top - box.top };
      /* A holder carries what it holds along. */
      const carried = nearest(shifts, element.parentElement) ?? { x: 0, y: 0 };
      shifts.set(element, full);
      glide(
        element,
        { x: full.x - carried.x, y: full.y - carried.y },
        arrival === "moved",
        delay,
      );
    } else if (
      arrival === "new" &&
      isPart &&
      !nearest(entered, element.parentElement)
    ) {
      /* A group that takes rows over brings only its heading. */
      const takesOver = stayed.some((other) => element.contains(other));
      const part = takesOver
        ? element.querySelector<HTMLElement>(":scope > .grouped-head")
        : element;
      if (!part) continue;
      if (part === element) entered.set(element, true);
      enter(part);
    }
  }
}

function tint(row: Element): Animation {
  const strength = cssValue("--motion-tint");
  return row.animate(
    [
      { opacity: strength },
      { opacity: strength, offset: 0.45 },
      { opacity: 0 },
    ],
    {
      pseudoElement: "::after",
      duration: cssMilliseconds("--motion-tint-time"),
      delay: cssMilliseconds("--motion-enter-delay"),
      fill: "backwards",
    },
  );
}

function enter(element: HTMLElement): void {
  const entry = track(
    entries,
    element.animate(
      [
        { opacity: 0, transform: cssValue("--motion-enter-from") },
        { opacity: 1, transform: "none" },
      ],
      {
        duration: cssMilliseconds("--motion-enter"),
        delay: cssMilliseconds("--motion-enter-delay"),
        easing: cssValue("--motion-glide-ease"),
        fill: "backwards",
      },
    ),
  );
  const rows = element.matches("li")
    ? [element]
    : [...element.querySelectorAll(".grouped-rows > li")];
  mark(element, "data-arrived", "", [entry]);
  for (const row of rows)
    mark(
      row,
      "data-arrived",
      "",
      row === element ? [entry, tint(row)] : [tint(row)],
    );
}

function glide(
  element: HTMLElement,
  from: Offset,
  travelled: boolean,
  delay: number,
): void {
  const tinted = travelled && element.matches("li");
  const moves = Math.abs(from.x) >= 0.5 || Math.abs(from.y) >= 0.5;
  const animations: Animation[] = [];
  if (moves) {
    const movement = track(
      glides,
      element.animate(
        [
          { transform: `translate(${from.x}px, ${from.y}px)` },
          { transform: "none" },
        ],
        {
          duration: cssMilliseconds("--motion-glide"),
          easing: cssValue("--motion-glide-ease"),
          delay,
          fill: "backwards",
          /* On top of an entry that is still running. */
          composite: "add",
        },
      ),
    );
    animations.push(movement);
    mark(element, "data-gliding", travelled ? "across" : "", [movement]);
  }
  if (tinted) mark(element, "data-arrived", "moved", [tint(element)]);
}

function playSigns(after: Reading, news: News): void {
  const timing: KeyframeAnimationOptions = {
    duration: cssMilliseconds("--motion-mark"),
    easing: cssValue("--motion-ease"),
  };
  const from = cssValue("--motion-mark-from");
  for (const key of news.changed) {
    const element = after.signElements.get(key)!;
    mark(element, "data-changed", "", [
      element.animate([{ opacity: from }, { opacity: 1 }], timing),
    ]);
  }
  for (const key of news.grew) {
    const element = after.signElements.get(key)!;
    mark(element, "data-grew", "", [
      element.animate([{ opacity: from }, { opacity: 1 }], timing),
      /* Added to whatever transform places the count. */
      element.animate(
        [
          { transform: "scale(1)" },
          { transform: `scale(${cssValue("--motion-grow")})` },
          { transform: "scale(1)" },
        ],
        { ...timing, composite: "add" },
      ),
    ]);
  }
}
