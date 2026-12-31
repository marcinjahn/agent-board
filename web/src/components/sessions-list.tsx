/* The list of sessions, and what is measured and scrolled of it once the page is drawn. */

import { Component, createRef } from "preact";
import { useLayoutEffect } from "preact/hooks";

import { barStands } from "../frame.ts";
import { boardNow } from "../kept-clock.ts";
import { openDeploys, openFromList, toggleEnded } from "../open-session.ts";
import { pagePane } from "../page.tsx";
import { deploysRow } from "../rules/deploys.ts";
import type { DeploysRow } from "../rules/deploys.ts";
import { DEPLOYS } from "../rules/fragment.ts";
import { lineWords } from "../rules/line-parts.ts";
import * as PageLayout from "../rules/page-layout.ts";
import type { Arrangement } from "../rules/page-layout.ts";
import { SESSION_GROUPS } from "../rules/session-groups.ts";
import type { SessionRow } from "../rules/session-groups.ts";
import type { WaitingCount } from "../rules/session-state.ts";
import { silencedEnding, taggedEnding } from "../rules/session-tag.ts";
import type { SessionTag } from "../rules/session-tag.ts";
import {
  displayedTitle,
  endedSessions,
  isEnded,
  listInSight,
  sessionRows,
  sessionShown,
  silenceShown,
  tabbedSessions,
  tabsWanted,
} from "../sessions.ts";
import type { RowOfSession } from "../sessions.ts";
import * as DeploysStore from "../stores/deploys.ts";
import * as DrawingStore from "../stores/drawing.ts";
import * as LayoutStore from "../stores/layout.ts";
import * as SelectionStore from "../stores/selection.ts";
import { ListGroup, ListRow } from "./grouped-list.tsx";
import { LineParts } from "./line-parts.tsx";
import { Count } from "./marks.tsx";
import { RowFigure } from "./session-figure.tsx";

/* The row that opens the deploys, which on a phone leads to a page of its own. */
type DeploysEntrance = DeploysRow & { leadsOn: boolean };

/* What the row of a session or of a starting session shows. */
type Tab = SessionRow &
  WaitingCount & {
    id: string;
    title: string;
    current: boolean;
    ended: boolean;
    tag: SessionTag | null;
    /** See RowOfSession. */
    calls: boolean;
    /** The row leads to a page of its own. */
    leadsOn: boolean;
  };

export type SessionsSnapshot = {
  hidden: boolean;
  /** Null while the board says nothing of the deploys. */
  deploys: DeploysEntrance | null;
  tabs: Tab[];
  /** How many have ended, with a row or without, and how many of them are silenced. */
  ended: number;
  endedSilenced: number;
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

function tabOf(row: RowOfSession, arrangement: Arrangement): Tab {
  const { session, ...shown } = row;
  return {
    ...shown,
    id: session.id,
    title: displayedTitle(session),
    current: session.id === SelectionStore.sid.value,
    ended: isEnded(session),
    leadsOn: arrangement === "phone",
  };
}

export function readSessions(arrangement: Arrangement): SessionsSnapshot {
  const tabs = sessionRows().map((row) => tabOf(row, arrangement));
  const endedOnScreen = tabs.filter(
    (tab) => tab.current && tab.group === "ended",
  );
  const endedElsewhere = endedSessions();
  const deploys = deploysRow(
    DeploysStore.summary.value,
    DeploysStore.chosen.value,
  );
  return {
    hidden:
      (!tabsWanted() && !deploys) ||
      (arrangement === "phone" && !listInSight()),
    deploys: deploys && { ...deploys, leadsOn: arrangement === "phone" },
    tabs,
    ended: endedElsewhere.length + endedOnScreen.length,
    endedSilenced:
      endedElsewhere.filter(silenceShown).length +
      endedOnScreen.filter((tab) => tab.silenced).length,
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
        {sessions && <Groups sessions={sessions} timeLabels={timeLabels} />}
      </div>
      <MoreBelowLine {...moreBelow} />
    </nav>
  );
}

function Groups({
  sessions,
  timeLabels,
}: {
  sessions: SessionsSnapshot;
  timeLabels: number;
}) {
  const { deploys } = sessions;
  return (
    <>
      {deploys && (
        <div class="grouped" id="deploys-row">
          <ul class="grouped-rows" role="list">
            <DeploysTab {...deploys} />
          </ul>
        </div>
      )}
      {SESSION_GROUPS.map(({ name, label }) => {
        const tabs = sessions.tabs.filter((tab) => tab.group === name);
        const all = name === "ended" ? sessions.ended : tabs.length;
        if (all === 0) return null;
        const silenced =
          name === "ended"
            ? sessions.endedSilenced
            : tabs.filter((tab) => tab.silenced).length;
        return (
          <ListGroup
            key={name}
            id={"sessions-" + name}
            label={label}
            number={all - silenced}
            aside={
              silenced > 0 ? "·\u00a0" + silenced + "\u00a0silenced" : undefined
            }
            fold={
              name === "ended"
                ? {
                    id: "ended-toggle",
                    open: sessions.showEnded,
                    tip: "Sessions whose Claude Code has ended",
                    onToggle: toggleEnded,
                  }
                : undefined
            }
          >
            {tabs.map((tab) => (
              <Row key={tab.id} tab={tab} timeLabels={timeLabels} />
            ))}
          </ListGroup>
        );
      })}
    </>
  );
}

/* The number alone says that something waits, so the row has no mark. */
function DeploysTab({ parts, waiting, current, leadsOn }: DeploysEntrance) {
  return (
    <ListRow
      id="tab-deploys"
      class="tab"
      title="Deploys"
      line={parts.length > 0 && <LineParts parts={parts} />}
      count={waiting > 0 && <Count counted={{ count: waiting, toRead: 0 }} />}
      chevron={leadsOn}
      aria-current={current ? "true" : undefined}
      data-waiting={waiting > 0 ? "" : undefined}
      onClick={openDeploys}
    />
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
    const ending = taggedEnding(tab.tag) + silencedEnding(tab.silenced);
    return (
      <ListRow
        id={rowId(tab.id)}
        class="tab"
        mark={tab.mark}
        title={tab.title}
        tip={tab.title + "\n" + lineWords(tab.parts, boardNow()) + ending}
        tag={tab.tag}
        /* In its own group a paused session has the bars as its mark. */
        paused={tab.paused && tab.group === "waiting"}
        silenced={tab.silenced}
        strong={tab.calls}
        faint={tab.group === "ended"}
        line={<LineParts parts={tab.parts} />}
        lineEnd={
          <RowFigure
            sid={tab.id}
            ended={tab.ended}
            form={tab.leadsOn ? "full" : "short"}
          />
        }
        count={tab.count > 0 && <Count counted={tab} />}
        chevron={tab.leadsOn}
        aria-current={tab.current ? "true" : undefined}
        data-waiting={tab.calls ? "" : undefined}
        onClick={() => openFromList(tab.id)}
      />
    );
  }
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

/* The list is not in the page while the sessions pane is closed to a rail. */
function inPage(): boolean {
  return nav.current !== null;
}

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
  if (!inPage()) return;
  const { nav, list, line } = elements();
  const overflows = listOverflows();
  drawLine({ overflows });
  if (!overflows) {
    nav.style.removeProperty("--more-reserve");
    return;
  }
  const rows = [...list.querySelectorAll(".tab")].map((row) => {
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
  return !inPage() || elements().nav.hidden
    ? DrawingStore.listTop.value
    : listScroller().scrollTop;
}

export function scrollListTo(top: number): void {
  DrawingStore.listTop.value = top;
  if (!inPage() || elements().nav.hidden) return;
  const scroller = listScroller();
  /* Even a scroll to the same place would end one that a finger set going. */
  if (scroller.scrollTop !== top) scroller.scrollTop = top;
}

/* Moves the list itself, never the page, and only when the selected session changed: the
   board re-renders on every refresh and must not pull a list the user is scrolling. */
export function revealNewCurrentTab(): void {
  if (!inPage()) return;
  const { nav, list } = elements();
  const current = DeploysStore.chosen.value
    ? DEPLOYS
    : SelectionStore.sid.value;
  if (nav.hidden || DrawingStore.listSid.value === current) return;
  const tab = list.querySelector('.tab[aria-current="true"]');
  if (!tab) return;
  DrawingStore.listSid.value = current;
  const seen = nav.getBoundingClientRect();
  const box = tab.getBoundingClientRect();
  const bottom =
    seen.bottom - (parseFloat(getComputedStyle(nav).scrollPaddingBottom) || 0);
  if (box.top < seen.top) nav.scrollTop += box.top - seen.top;
  else if (box.bottom > bottom) nav.scrollTop += box.bottom - bottom;
}

/* Focuses the row of the session `sid`, else the first one, and says whether there is one. */
export function focusTab(sid: string | null): boolean {
  if (!inPage()) return false;
  const { list } = elements();
  const rows = [...list.querySelectorAll<HTMLElement>(".tab")];
  const tab = rows.find((row) => row.id === rowId(sid ?? "")) ?? rows[0];
  tab?.focus();
  return tab !== undefined;
}
