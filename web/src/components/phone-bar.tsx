/* The bar that heads the page of a phone: the title that opens the sessions page, the view switch
   and the button of the session menu. The menu itself is `#control-bar`, which `control-bar.ts`
   puts behind them. */

import { createRef } from "preact";

import * as Marks from "../marks.ts";
import { barStands } from "../frame.ts";
import { pageScript } from "../page-script.ts";
import type { View } from "../rules/page-layout.ts";
import type { ShownState } from "../rules/session-state.ts";
import {
  controlLive,
  currentSession,
  displayedTitle,
  otherSessionsWaiting,
  sessionShown,
  waitingCount,
} from "../sessions.ts";
import type { ListedSession } from "../sessions.ts";
import * as BoardStore from "../stores/board.ts";
import * as LayoutStore from "../stores/layout.ts";
import * as SelectionStore from "../stores/selection.ts";
import * as TerminalStore from "../stores/terminal.ts";
import { Count, Icon, ViewCount } from "./marks.tsx";

export type BarTitle = {
  name: string;
  /** The state in words, or what the terminal says while it is not connected. */
  label: string;
  /** Null where a count or words alone say the state. */
  mark: Pick<ShownState, "shape" | "tone"> | null;
  count: (Pick<ShownState, "count" | "label"> & { isMark: boolean }) | null;
  /** How many other sessions wait for the user. */
  others: number;
};

export type BarSnapshot = {
  /** Null where the bar has no view switch. */
  views: { sid: string; current: View; waiting: number } | null;
  menuUsable: boolean;
  /** Null while the bar does not head the page. */
  title: BarTitle | null;
};

/* ---------- what is read from the stores ---------- */

export function readBar(): BarSnapshot {
  const session = BoardStore.phase.value === "ready" ? currentSession() : undefined;
  return {
    views:
      session && barStands() && LayoutStore.shown.value.switcher
        ? {
            sid: session.id,
            current: SelectionStore.view.value,
            waiting: waitingCount(session),
          }
        : null,
    /* The menu of a session that is not live holds nothing. */
    menuUsable: controlLive(),
    title: readBarTitle(),
  };
}

export function readBarTitle(): BarTitle | null {
  if (!barStands()) return null;
  const session = BoardStore.phase.value === "ready" ? currentSession() : undefined;
  const shown = session && !session.unreadable ? sessionShown(session) : null;
  const note = session ? terminalNote(session) : "";
  const isMark = shown?.shape === "count";
  return {
    name: session ? displayedTitle(session) : "Sessions",
    label: note || (shown?.label ?? ""),
    mark: !note && shown?.shape && !isMark ? { shape: shown.shape, tone: shown.tone } : null,
    count: shown && shown.count > 0 ? { count: shown.count, label: shown.label, isMark } : null,
    others: otherSessionsWaiting(),
  };
}

/* What the terminal of the open Control view says while it is not connected, in its short form
   where it has one; "" otherwise. */
function terminalNote(session: ListedSession): string {
  if (
    !TerminalStore.terminal.value ||
    LayoutStore.shown.value.decisions ||
    TerminalStore.controlSid.value !== session.id
  )
    return "";
  const line = TerminalStore.stateLine.value;
  return line === "Connected" ? "" : TerminalStore.stateBrief.value || line;
}

/* ---------- what is drawn ---------- */

const bar = createRef<HTMLDivElement>();
const titleButton = createRef<HTMLButtonElement>();
const menuButton = createRef<HTMLButtonElement>();

export function PhoneBar({
  hidden,
  views,
  menuUsable,
  title,
  pageOpen,
  menuOpen,
  onTitle,
  onMenuButton,
}: BarSnapshot & {
  hidden: boolean;
  /** The sessions page is open. */
  pageOpen: boolean;
  menuOpen: boolean;
  onTitle: () => void;
  onMenuButton: () => void;
}) {
  return (
    <div ref={bar} class="phone-bar" id="phone-bar" hidden={hidden}>
      <button
        ref={titleButton}
        type="button"
        class="bar-title"
        id="sessions-switch"
        aria-expanded={pageOpen ? "true" : "false"}
        aria-controls="tabs"
        aria-labelledby="bar-name"
        aria-describedby="bar-state bar-others"
        onClick={onTitle}
      >
        <TitleContent title={title} />
        <Icon name="fold" />
      </button>
      <div class="views" id="bar-views" role="group" aria-label="View">
        {views && <ViewButtons {...views} />}
      </div>
      <button
        ref={menuButton}
        type="button"
        class="btn quiet"
        id="control-menu"
        aria-label="Session menu"
        aria-expanded={menuOpen ? "true" : "false"}
        aria-controls="control-bar"
        disabled={!menuUsable}
        onClick={onMenuButton}
      >
        <Icon name="more" />
      </button>
    </div>
  );
}

/* The count of what waits, the session's title over its state, and how many other sessions wait. A
   count that is the mark of the state stands in the lead like any other. */
function TitleContent({ title }: { title: BarTitle | null }) {
  const mark = title?.mark;
  return (
    <>
      <span class="bar-lead" id="bar-lead">
        {title?.count && <Count shown={title.count} isMark={title.count.isMark} />}
      </span>
      <span class="bar-text">
        <span class="bar-name" id="bar-name">
          {title?.name}
        </span>
        <span class="bar-state" id="bar-state" hidden={!title?.label}>
          <span id="bar-mark" aria-hidden="true" class={mark ? Marks.markClass(mark) : undefined}>
            {mark?.shape && <Icon name={mark.shape} />}
          </span>
          <span class="bar-label" id="bar-label">
            {title?.label || null}
          </span>
        </span>
      </span>
      <span class="bar-others" id="bar-others">
        {title && title.others > 0 && <OthersCount count={title.others} />}
      </span>
    </>
  );
}

function OthersCount({ count }: { count: number }) {
  const said = count + (count === 1 ? " other session" : " other sessions") + " waiting for you";
  return (
    <span class="count count-mark" role="img" title={said} aria-label={said}>
      {"+" + count}
    </span>
  );
}

function ViewButtons({ sid, current, waiting }: NonNullable<BarSnapshot["views"]>) {
  return (
    <>
      {Marks.VIEW_BUTTONS.map(({ view, label }) => (
        <button
          key={view}
          {...Marks.viewButtonAttributes(view, current)}
          onClick={() => pageScript().openSession(sid, view)}
        >
          {label}
          {view === "decisions" && <ViewCount count={waiting} />}
        </button>
      ))}
    </>
  );
}

/* ---------- what is measured and focused ---------- */

export function barElement(): HTMLElement {
  if (!bar.current) throw new Error("the bar is not on the page");
  return bar.current;
}

/* 0 while the bar is hidden, as is its lower edge. */
export function barHeight(): number {
  return barElement().offsetHeight;
}

export function barBottom(): number {
  return barElement().getBoundingClientRect().bottom;
}

export function barHasFocus(): boolean {
  return barElement().contains(document.activeElement);
}

export function focusBarTitle(options?: FocusOptions): void {
  titleButton.current?.focus(options);
}

export function focusMenuButton(): void {
  menuButton.current?.focus();
}

export function isInMenuButton(target: Node): boolean {
  return !!menuButton.current?.contains(target);
}
