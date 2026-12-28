/* The bar that heads the page of a phone. Over the sessions list it names the list and has the
   Settings button; over a session it has the way back to the list, the session's name and state and
   the button of its menu. */

import { createRef } from "preact";
import type { ComponentChildren } from "preact";

import * as Marks from "../marks.ts";
import { barStands } from "../frame.ts";
import { stateWords } from "../rules/session-state.ts";
import type { ShownState } from "../rules/session-state.ts";
import {
  currentSession,
  displayedTitle,
  isEnded,
  otherSessionsWaiting,
  sessionShown,
} from "../sessions.ts";
import type { ListedSession } from "../sessions.ts";
import * as BoardStore from "../stores/board.ts";
import * as LayoutStore from "../stores/layout.ts";
import * as TerminalStore from "../stores/terminal.ts";
import { Icon } from "./marks.tsx";

/* What the bar says of the session on screen. */
export type BarTitle = {
  name: string;
  /** The state in words; "" where `note` stands in its place. */
  label: string;
  /** What the terminal says while it is not connected, else "". */
  note: string;
  /** Null where words alone say the state. */
  mark: Pick<ShownState, "shape" | "tone"> | null;
  /** How many other sessions wait for the user. */
  others: number;
};

/* ---------- what is read from the stores ---------- */

/* Null while the bar does not head the page or there is no session on screen. */
export function readBarTitle(): BarTitle | null {
  if (!barStands()) return null;
  const session =
    BoardStore.phase.value === "ready" ? currentSession() : undefined;
  if (!session) return null;
  /* Of a board that cannot be read only the end of its session is known. */
  const shown =
    session.unreadable && !isEnded(session) ? null : sessionShown(session);
  /* That the session is ending is said over what its terminal says meanwhile. */
  const note = shown?.state === "ending" ? "" : terminalNote(session);
  return {
    name: displayedTitle(session),
    label: note || !shown ? "" : stateWords(shown),
    note,
    /* The shape "count" is a count itself, which the bar does not have. */
    mark:
      !note && shown?.shape && shown.shape !== "count"
        ? { shape: shown.shape, tone: shown.tone }
        : null,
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
          {settingsButton}
        </>
      ) : (
        <>
          <BackButton others={title?.others ?? 0} onPress={onBack} />
          {/* A shortcut of the touch alone, so it is not told as a control. */}
          <div class="bar-text" onClick={onName}>
            {title && <TitleContent title={title} />}
          </div>
          {menuButton}
        </>
      )}
    </div>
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

/* The session's name over its state. */
function TitleContent({
  title: { name, label, note, mark },
}: {
  title: BarTitle;
}) {
  return (
    <>
      <span class="bar-name" id="bar-name">
        {name}
      </span>
      <span class="bar-state" id="bar-state" hidden={!label && !note}>
        {mark?.shape && (
          <span id="bar-mark" aria-hidden="true" class={Marks.markClass(mark)}>
            <Icon name={mark.shape} />
          </span>
        )}
        {note ? (
          <span class="bar-note" id="bar-note">
            {note}
          </span>
        ) : (
          <span class="bar-label" id="bar-label">
            {label}
          </span>
        )}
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
