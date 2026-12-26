import { createRef } from "preact";

import type { Place } from "../place.ts";
import type { Arrangement, DividerValues, ShownViews } from "../rules/page-layout.ts";
import type { StartRequest } from "../start-form.ts";
import type { HandleId } from "../stores/layout.ts";
import { DecisionsView } from "./decisions-view.tsx";
import type { DecisionsSnapshot } from "./decisions-view.tsx";
import { HandedOver } from "./handed-over.tsx";
import { Handle } from "./handle.tsx";
import { KeyHints } from "./key-hints.tsx";
import { Note } from "./note.tsx";
import { NotificationsControl } from "./notifications-control.tsx";
import { OpenOnPhone } from "./open-on-phone.tsx";
import { PhoneBar } from "./phone-bar.tsx";
import type { BarSnapshot } from "./phone-bar.tsx";
import type { RowValues } from "./row-values.ts";
import { SessionsList } from "./sessions-list.tsx";
import type { MoreBelow, SessionsSnapshot } from "./sessions-list.tsx";
import { StartButton } from "./start-button.tsx";
import { StartForm } from "./start-form.tsx";
import { TerminalRail } from "./terminal-rail.tsx";
import type { RailSnapshot } from "./terminal-rail.tsx";

/* What one redraw shows, read from the stores once for all parts. */
export type PageSnapshot = {
  arrangement: Arrangement;
  shown: ShownViews;
  /** The board was read. */
  ready: boolean;
  sessions: SessionsSnapshot;
  /** The terminal stands beside the Decisions view, open or closed. */
  besideTerminal: boolean;
  /** The sessions page is open. */
  pageOpen: boolean;
  /** Null while the Control view is not closed. */
  rail: RailSnapshot | null;
};

/* `snapshot` is null until the first redraw. The others change between redraws as well. */
export type PageProps = {
  snapshot: PageSnapshot | null;
  decisions: DecisionsSnapshot | null;
  rowValues: RowValues;
  place: Place | null;
  bar: BarSnapshot;
  barShown: boolean;
  menuOpen: boolean;
  startFormShown: boolean;
  timeLabels: number;
  moreBelow: MoreBelow;
  note: string;
  /** Of each handle that was on screen, the values it had last. */
  handleValues: Partial<Record<HandleId, DividerValues>>;
  onListScroll: () => void;
  onListResize: () => void;
  onBarTitle: () => void;
  onMenuButton: () => void;
  onOpenTerminal: () => void;
  onStartButton: () => void;
  onCloseStartForm: () => void;
  onStart: (request: StartRequest) => void;
};

export function Page(props: PageProps) {
  return (
    <>
      <PhoneBar
        {...props.bar}
        hidden={!props.barShown}
        pageOpen={!!props.snapshot?.pageOpen}
        menuOpen={props.menuOpen}
        onTitle={props.onBarTitle}
        onMenuButton={props.onMenuButton}
      />
      <SessionsColumn {...props} />
      <Handle
        id="sessions-handle"
        class="sessions-handle"
        label="Width of the sessions list"
        controls="sessions"
        values={props.handleValues["sessions-handle"]}
      />
      <Workspace {...props} />
    </>
  );
}

const startBar = createRef<HTMLDivElement>();
const scroller = createRef<HTMLDivElement>();

/* What scrolls the workspace where its columns do not scroll by themselves. */
export function mainScroll(): HTMLElement {
  if (!scroller.current) throw new Error("the workspace is not on the page");
  return scroller.current;
}

export function observeStartBar(observer: ResizeObserver): void {
  if (startBar.current) observer.observe(startBar.current);
}

/* On a phone the list is a page of its own with the start button at its end; elsewhere it stands
   at the side with the button at its head. */
function SessionsColumn({
  snapshot,
  startFormShown,
  timeLabels,
  moreBelow,
  onListScroll,
  onListResize,
  onStartButton,
}: PageProps) {
  const paged = snapshot?.arrangement === "phone";
  const ready = !!snapshot?.ready;
  const startButton = (
    <StartButton hidden={!ready} expanded={startFormShown} onPress={onStartButton} />
  );
  return (
    <div class="sessions" id="sessions">
      <div ref={startBar} class="start-bar" id="start-bar" hidden={paged || !ready}>
        <h2 class="sessions-title">Sessions</h2>
        {!paged && startButton}
      </div>
      <SessionsList
        sessions={snapshot && snapshot.sessions}
        moreBelow={moreBelow}
        timeLabels={timeLabels}
        onScroll={onListScroll}
        onResize={onListResize}
      >
        {paged && startButton}
      </SessionsList>
      <SessionsFoot snapshot={snapshot} />
    </div>
  );
}

/* Nothing behind the sessions page takes the focus. */
function SessionsFoot({ snapshot }: { snapshot: PageSnapshot | null }) {
  return (
    <div class="sessions-foot" inert={!!snapshot?.pageOpen}>
      <KeyHints hidden={!snapshot?.ready} terminal={!!snapshot?.besideTerminal} />
      <NotificationsControl />
      <OpenOnPhone />
    </div>
  );
}

function Workspace({
  snapshot,
  decisions,
  rowValues,
  place,
  note,
  handleValues,
  onOpenTerminal,
  onCloseStartForm,
  onStart,
}: PageProps) {
  return (
    <div class="workspace" inert={!!snapshot?.pageOpen}>
      <div ref={scroller} class="main-scroll" id="main-scroll">
        <StartForm onClose={onCloseStartForm} onSubmit={onStart} />
        <Note text={note} />
        <DecisionsView decisions={decisions} rowValues={rowValues} place={place} />
      </div>
      <Handle
        id="divider"
        class="divider"
        label="Width of the Decisions half"
        controls="app"
        values={handleValues.divider}
      />
      <ControlView />
      <TerminalRail state={snapshot && snapshot.rail} onOpen={onOpenTerminal} />
    </div>
  );
}

function ControlView() {
  return (
    <HandedOver as="section" class="control" id="control" aria-label="Control view" hidden>
      <p class="goal" id="control-hint" role="status" hidden></p>
      <div class="control-live" id="control-live" hidden>
        <HandedOver as="div" class="control-bar" id="control-bar">
          <span class="control-said">
            <span id="control-mark" aria-hidden="true"></span>
            <span class="control-state" id="control-state" role="status"></span>
          </span>
          <span class="control-keys" id="control-keys" hidden></span>
          <div class="control-actions" id="control-actions"></div>
          <button
            type="button"
            class="btn"
            id="terminal-close"
            aria-label="Close the terminal"
            title="Close the terminal"
            hidden
          >
            Close
          </button>
        </HandedOver>
        <div class="terminal-frame" id="terminal-frame"></div>
        <div class="control-input">
          <div class="image-status" id="image-status" role="status"></div>
          <div
            class="pending-images"
            id="pending-images"
            role="list"
            aria-label="Pending images"
            hidden
          ></div>
          <div class="message-box" id="message-box"></div>
          <div class="key-row" id="key-row"></div>
        </div>
      </div>
    </HandedOver>
  );
}
