/* The list of sessions, and what is measured and scrolled of it once the page is drawn. */

import { Component, createRef } from "preact";
import { useLayoutEffect } from "preact/hooks";

import { countWords, toReadAfter } from "../marks.ts";
import { barStands } from "../frame.ts";
import { openFromList, toggleEnded } from "../open-session.ts";
import { pagePane } from "../page.tsx";
import * as PageLayout from "../rules/page-layout.ts";
import type { Arrangement } from "../rules/page-layout.ts";
import type { ShownState } from "../rules/session-state.ts";
import { ago } from "../rules/time-ago.ts";
import {
  displayedTitle,
  endedSessions,
  isEnded,
  listInSight,
  sessionShown,
  tabbedSessions,
  tabsWanted,
} from "../sessions.ts";
import type { ListedSession } from "../sessions.ts";
import * as DrawingStore from "../stores/drawing.ts";
import * as LayoutStore from "../stores/layout.ts";
import * as SelectionStore from "../stores/selection.ts";
import { Icon, NeedsBand, StateMark, TroubleSign } from "./marks.tsx";

/* What the row of a session or of a starting session shows. */
type Tab = Pick<
  ShownState,
  | "state"
  | "shape"
  | "tone"
  | "label"
  | "count"
  | "toRead"
  | "trouble"
  | "since"
> & {
  id: string;
  title: string;
  /** The row says the state in words too. */
  worded: boolean;
  waiting: boolean;
  current: boolean;
  starting: boolean;
  ended: boolean;
};

export type SessionsSnapshot = {
  hidden: boolean;
  tabs: Tab[];
  ended: number;
  showEnded: boolean;
  /** See tabStates(). */
  states: string;
};

/* `below` is what was last measured, null before that. */
export type MoreBelow = {
  overflows: boolean;
  below: { rows: number; waiting: number } | null;
};

/* ---------- what is read from the stores ---------- */

/* Which sessions have a row and the state of each, which time alone can change. */
export function tabStates(): string {
  return tabbedSessions()
    .map((session) => session.id + "=" + sessionShown(session).state)
    .join(" ");
}

function tabOf(session: ListedSession, arrangement: Arrangement): Tab {
  const shown = sessionShown(session);
  /* The list that is a page says the state in words too; the one at the side has its mark alone. */
  const worded = arrangement === "phone" && shown.label !== "";
  return {
    id: session.id,
    title: displayedTitle(session),
    state: shown.state,
    shape: shown.shape,
    tone: shown.tone,
    label: shown.label,
    worded,
    since: worded ? shown.since : "",
    count: shown.count,
    toRead: shown.toRead,
    trouble: shown.trouble,
    waiting: shown.state === "waiting",
    current: session.id === SelectionStore.sid.value,
    starting: !!session.starting,
    ended: isEnded(session),
  };
}

export function readSessions(arrangement: Arrangement): SessionsSnapshot {
  return {
    hidden: !tabsWanted() || (arrangement === "phone" && !listInSight()),
    tabs: tabbedSessions().map((session) => tabOf(session, arrangement)),
    ended: endedSessions().length,
    showEnded: SelectionStore.showEnded.value,
    states: tabStates(),
  };
}

/* ---------- what is drawn ---------- */

const nav = createRef<HTMLElement>();
const list = createRef<HTMLDivElement>();
const line = createRef<HTMLButtonElement>();

/* `sessions` is null until the first redraw. `timeLabels` changes when the rows are to say anew
   how long ago something was. */
export function SessionsList({
  sessions,
  moreBelow,
  timeLabels,
  onScroll,
  onResize,
}: {
  sessions: SessionsSnapshot | null;
  moreBelow: MoreBelow;
  timeLabels: number;
  onScroll: () => void;
  onResize: () => void;
}) {
  useLayoutEffect(() => {
    /* A frame later, as fitting the list may change the size of what is observed. */
    const observer = new ResizeObserver(() => requestAnimationFrame(onResize));
    if (nav.current) observer.observe(nav.current);
    if (list.current) observer.observe(list.current);
    return () => observer.disconnect();
  }, [onResize]);
  return (
    <nav
      ref={nav}
      class="tabs"
      id="tabs"
      aria-label="Sessions"
      hidden={!sessions || sessions.hidden}
      onScroll={onScroll}
    >
      <div ref={list} class="tab-list" id="tab-list">
        {sessions?.tabs.map((tab) => (
          <Row key={tab.id} tab={tab} timeLabels={timeLabels} />
        ))}
        {sessions && sessions.ended > 0 && (
          <EndedToggle ended={sessions.ended} shown={sessions.showEnded} />
        )}
      </div>
      <MoreBelowLine {...moreBelow} />
    </nav>
  );
}

function rowId(sid: string): string {
  return "tab-" + sid;
}

type RowProps = { tab: Tab; timeLabels: number };

/* A row is drawn again only when what it shows changed or its time label is due, so that the
   label never changes by itself between the two. */
class Row extends Component<RowProps> {
  override shouldComponentUpdate(next: RowProps): boolean {
    return (
      next.timeLabels !== this.props.timeLabels ||
      JSON.stringify(next.tab) !== JSON.stringify(this.props.tab)
    );
  }

  override render({ tab }: RowProps) {
    const words = countWords(tab);
    return (
      <button
        type="button"
        id={rowId(tab.id)}
        class={
          "tab" +
          (tab.starting ? " starting" : "") +
          (tab.ended ? " ended" : "")
        }
        title={tab.title}
        aria-current={tab.current ? "true" : undefined}
        data-waiting={tab.waiting ? "" : undefined}
        onClick={() => openFromList(tab.id)}
      >
        <span class="tab-lead">
          {!tab.waiting && <StateMark shown={tab} worded={tab.worded} />}
        </span>
        <span class="tab-title">{tab.title}</span>
        {tab.worded && !tab.waiting && (
          <span class="tab-state">
            {tab.label}
            <SinceBeside since={tab.since} />
          </span>
        )}
        <span class="tab-end">
          {tab.trouble && <TroubleSign trouble={tab.trouble} />}
        </span>
        {(tab.waiting || tab.count > 0) && (
          <NeedsBand counted={tab}>
            {words.lead}
            {tab.waiting && <SinceBeside since={tab.since} />}
            {toReadAfter(words.toRead)}
          </NeedsBand>
        )}
      </button>
    );
  }
}

/* How long the state named before it has lasted, where that is known. */
function SinceBeside({ since }: { since: string }) {
  const time = ago(since);
  if (time === "") return null;
  return (
    <>
      {" · "}
      <span data-ts={since}>{time}</span>
    </>
  );
}

function EndedToggle({ ended, shown }: { ended: number; shown: boolean }) {
  return (
    <button
      class="tab more"
      type="button"
      id="ended-toggle"
      title="Sessions whose Claude Code has ended"
      aria-expanded={shown ? "true" : "false"}
      onClick={toggleEnded}
    >
      <span>{shown ? "Hide ended" : ended + " ended"}</span>
      <Icon name="fold" />
    </button>
  );
}

/* The line at the lower edge of the list. */
function MoreBelowLine({ overflows, below }: MoreBelow) {
  return (
    <button
      ref={line}
      type="button"
      class="tabs-more"
      id="tabs-more"
      hidden={!overflows}
      data-below={below ? String(below.rows) : undefined}
      onClick={scrollListOn}
    >
      {below && <span>{below.rows + " more below"}</span>}
      {below && below.waiting > 0 && (
        <span class="tabs-more-waiting">
          <span class="count count-mark">{below.waiting}</span>
          {" waiting for you"}
        </span>
      )}
    </button>
  );
}

/* ---------- what is measured and scrolled ---------- */

function elements() {
  if (!nav.current || !list.current || !line.current)
    throw new Error("the list of sessions is not on the page");
  return { nav: nav.current, list: list.current, line: line.current };
}

function scrollListOn(): void {
  const { nav, line } = elements();
  nav.scrollTop += nav.clientHeight - line.offsetHeight;
}

function listOverflows(): boolean {
  const { nav, list } = elements();
  return (
    LayoutStore.arrangement.value !== "phone" &&
    list.offsetHeight > nav.clientHeight
  );
}

/* Brings the line at the lower edge up to date; `drawLine` draws what it is given before it
   returns. The line keeps its room for as long as the list overflows, also with nothing left
   below, so that showing and clearing it never moves the rows. */
export function showRowsBelow(
  drawLine: (change: Partial<MoreBelow>) => void,
): void {
  const { nav, list, line } = elements();
  const overflows = listOverflows();
  drawLine({ overflows });
  if (!overflows) {
    nav.style.removeProperty("--more-reserve");
    return;
  }
  const rows = [...list.querySelectorAll(".tab:not(.more)")].map((row) => {
    const { top, bottom } = row.getBoundingClientRect();
    return { top, bottom, waiting: row.hasAttribute("data-waiting") };
  });
  const edge = nav.getBoundingClientRect().bottom - line.offsetHeight;
  drawLine({ below: PageLayout.belowEdge(rows, edge) });
  const reserve = line.offsetHeight + "px";
  if (nav.style.getPropertyValue("--more-reserve") !== reserve)
    nav.style.setProperty("--more-reserve", reserve);
}

/* What scrolls the list, as the page now stands: the pane where the list is a page, which it shares
   with the sessions, else the list itself. */
function listScroller(): HTMLElement {
  return barStands() ? pagePane() : elements().nav;
}

/* For a list that is off the page, how far it was scrolled when it left. */
export function listScroll(): number {
  return elements().nav.hidden
    ? DrawingStore.listTop.value
    : listScroller().scrollTop;
}

export function scrollListTo(top: number): void {
  DrawingStore.listTop.value = top;
  if (elements().nav.hidden) return;
  const scroller = listScroller();
  /* Even a scroll to the same place would end one that a finger set going. */
  if (scroller.scrollTop !== top) scroller.scrollTop = top;
}

/* Moves the list itself, never the page, and only when the selected session changed: the
   board re-renders on every refresh and must not pull a list the user is scrolling. */
export function revealNewCurrentTab(): void {
  const { nav } = elements();
  if (nav.hidden || DrawingStore.listSid.value === SelectionStore.sid.value)
    return;
  const tab = nav.querySelector('.tab[aria-current="true"]');
  if (!tab) return;
  DrawingStore.listSid.value = SelectionStore.sid.value;
  const seen = nav.getBoundingClientRect();
  const box = tab.getBoundingClientRect();
  const bottom =
    seen.bottom - (parseFloat(getComputedStyle(nav).scrollPaddingBottom) || 0);
  if (box.top < seen.top) nav.scrollTop += box.top - seen.top;
  else if (box.bottom > bottom) nav.scrollTop += box.bottom - bottom;
}

/* Focuses the row of the session `sid`, else the first one, and says whether there is one. */
export function focusTab(sid: string | null): boolean {
  const { list } = elements();
  const rows = [...list.querySelectorAll<HTMLElement>(".tab")];
  const tab = rows.find((row) => row.id === rowId(sid ?? "")) ?? rows[0];
  tab?.focus();
  return tab !== undefined;
}

export function listHasFocus(): boolean {
  return elements().nav.contains(document.activeElement);
}
