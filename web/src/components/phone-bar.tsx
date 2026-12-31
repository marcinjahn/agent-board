/* The bar that heads the page of a phone. Over the sessions list it names the list and has the
   Settings button; over a session it has the way back to the list, the session's name and state and
   the button of its menu. Over the deploys it has the way back and their name. */

import { createRef } from "preact";
import type { ComponentChildren } from "preact";

import { barStands } from "../frame.ts";
import { boardNow } from "../kept-clock.ts";
import { awayLine } from "../rules/host-away.ts";
import type { AwayLine } from "../rules/host-away.ts";
import { partWords } from "../rules/line-parts.ts";
import type { LinePart } from "../rules/line-parts.ts";
import type { RowMark } from "../rules/row-marks.ts";
import { taggedWords } from "../rules/session-tag.ts";
import type { SessionTag } from "../rules/session-tag.ts";
import { sessionStanding } from "../session-standing.ts";
import {
  currentSession,
  displayedTitle,
  isEnded,
  otherSessionsWaiting,
  sessionShown,
  silenceShown,
  tagShown,
} from "../sessions.ts";
import type { ListedSession } from "../sessions.ts";
import * as BoardStore from "../stores/board.ts";
import * as DeploysStore from "../stores/deploys.ts";
import * as KeptBoardStore from "../stores/kept-board.ts";
import * as LayoutStore from "../stores/layout.ts";
import * as TerminalStore from "../stores/terminal.ts";
import { Icon, Mark, SilencedBell } from "./marks.tsx";
import { HeadFigure } from "./session-figure.tsx";

/* What the bar says of the session or the deploys on screen. */
export type BarTitle = {
  /** Null for the deploys. */
  session: { sid: string; ended: boolean } | null;
  name: string;
  tag: SessionTag | null;
  silenced: boolean;
  /** The state, or the pause in its place; null where `note` stands in its place, or it is not known. */
  label: LinePart | null;
  /** What the terminal says while it is not connected, else "". */
  note: string;
  /** Null where `note` stands in the state's place, or the state is not known. */
  mark: RowMark | null;
  /** How many other sessions wait for the user. */
  others: number;
};

/* ---------- what is read from the stores ---------- */

const DEPLOYS_TITLE = {
  session: null,
  name: "Deploys",
  tag: null,
  silenced: false,
  label: null,
  note: "",
  mark: null,
} as const;

/* Null while the bar does not head the page or there is neither a session nor the deploys on
   screen. */
export function readBarTitle(): BarTitle | null {
  if (!barStands() || BoardStore.phase.value === "loading") return null;
  if (DeploysStore.chosen.value)
    return { ...DEPLOYS_TITLE, others: otherSessionsWaiting() };
  const session = currentSession();
  if (!session) return null;
  /* Of a board that cannot be read only the end of its session is known. */
  const shown =
    session.unreadable && !isEnded(session) ? null : sessionShown(session);
  /* That the session is ending is said over what its terminal says meanwhile. */
  const note = shown?.state === "ending" ? "" : terminalNote(session);
  const standing = note || !shown ? null : sessionStanding(session, shown);
  return {
    session: { sid: session.id, ended: isEnded(session) },
    name: displayedTitle(session),
    tag: tagShown(session),
    silenced: silenceShown(session),
    label: standing && standing.brief,
    note,
    mark: standing && standing.mark,
    others: otherSessionsWaiting(),
  };
}

/* What the terminal of the open Control view says while it is not connected, in its short form
   where it has one; "" otherwise. */
function terminalNote(session: ListedSession): string {
  if (
    !TerminalStore.terminal.value ||
    LayoutStore.shown.value.overview ||
    TerminalStore.controlSid.value !== session.id
  )
    return "";
  const line = TerminalStore.stateLine.value;
  return line === "Connected" ? "" : TerminalStore.stateBrief.value || line;
}

/* ---------- what is drawn ---------- */

const bar = createRef<HTMLDivElement>();
const backButton = createRef<HTMLButtonElement>();

export function PhoneBar({
  hidden,
  listInSight,
  title,
  settingsButton,
  menuButton,
  onBack,
  onName,
  onWheel,
}: {
  hidden: boolean;
  /** The sessions list is the page below the bar. */
  listInSight: boolean;
  title: BarTitle | null;
  settingsButton: ComponentChildren;
  menuButton: ComponentChildren;
  onBack: () => void;
  onName: () => void;
  onWheel: (event: WheelEvent) => void;
}) {
  const away = awayLine({
    offline: BoardStore.offline.value,
    keptFrom: KeptBoardStore.drawnFrom.value,
  });
  return (
    <div
      ref={bar}
      class="phone-bar"
      id="phone-bar"
      hidden={hidden}
      onWheel={onWheel}
    >
      {listInSight ? (
        <>
          <h2 class="bar-heading">Sessions</h2>
          {away && (
            <span class="bar-away" id="bar-away">
              <AwayWords {...away} />
            </span>
          )}
          {settingsButton}
        </>
      ) : (
        <>
          <BackButton others={title?.others ?? 0} onPress={onBack} />
          {/* A shortcut of the touch alone, so it is not told as a control. */}
          <div class="bar-text" onClick={onName}>
            {title && <TitleContent title={title} away={away} />}
          </div>
          {menuButton}
        </>
      )}
    </div>
  );
}

function AwayWords({ words, age }: AwayLine) {
  return (
    <span class="away-line">
      {words && <span class="away-words">{words}</span>}
      {age && <span class="away-age">{age}</span>}
    </span>
  );
}

/* The way up to the sessions list, with how many sessions wait there. */
function BackButton({
  others,
  onPress,
}: {
  others: number;
  onPress: () => void;
}) {
  const waiting =
    others > 0
      ? ", " +
        others +
        (others === 1 ? " other session" : " other sessions") +
        " waiting for you"
      : "";
  return (
    <button
      ref={backButton}
      type="button"
      class="btn quiet"
      id="sessions-back"
      aria-label={"Sessions" + waiting}
      onClick={onPress}
    >
      <Icon name="back" />
      {others > 0 && <span class="count count-mark">{others}</span>}
    </button>
  );
}

/* The session's name over its state, or over `away`: while the host does not answer, the state on the
   page is not known to hold. */
function TitleContent({
  title: { session, name, tag, silenced, label, note, mark },
  away,
}: {
  title: BarTitle;
  away: AwayLine | null;
}) {
  const said = away ? <AwayWords {...away} /> : note;
  const nameText = (
    <span class="bar-name" id="bar-name">
      {name}
    </span>
  );
  return (
    <>
      {tag || silenced ? (
        <span class="bar-tagged">
          {tag && (
            <span
              class={"tag-square tag-" + tag}
              role="img"
              aria-label={taggedWords(tag)}
            />
          )}
          {nameText}
          {silenced && <SilencedBell />}
        </span>
      ) : (
        nameText
      )}
      <span class="bar-state" id="bar-state" hidden={!label && !said}>
        {mark && !away && <Mark id="bar-mark" mark={mark} />}
        {said ? (
          <span class="bar-note" id="bar-note">
            {said}
          </span>
        ) : (
          <span class="bar-label" id="bar-label">
            {label && partWords(label, boardNow())}
          </span>
        )}
        {session && <HeadFigure {...session} />}
      </span>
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

export function focusBackButton(options?: FocusOptions): void {
  backButton.current?.focus(options);
}
