import { createRef } from "preact";

import type {
  Arrangement,
  DividerValues,
  ShownViews,
} from "../rules/page-layout.ts";
import type { StartRequest } from "../start-form.ts";
import type { HandleId } from "../stores/layout.ts";
import { BoardSettings } from "./board-settings.tsx";
import { BoardWarnings } from "./board-warnings.tsx";
import { ControlView } from "./control-view.tsx";
import type { ControlSnapshot } from "./control-view.tsx";
import { Handle } from "./handle.tsx";
import { EndNote, Note } from "./note.tsx";
import { Overview } from "./overview.tsx";
import type { OverviewSnapshot } from "./overview.tsx";
import { PhoneBar } from "./phone-bar.tsx";
import type { BarSnapshot } from "./phone-bar.tsx";
import type { RowValues } from "./row-values.ts";
import {
  SessionMenu,
  SessionMenuButton,
  SessionMenuSheet,
} from "./session-menu.tsx";
import type { MenuSnapshot } from "./session-menu.tsx";
import { SessionsList } from "./sessions-list.tsx";
import type { MoreBelow, SessionsSnapshot } from "./sessions-list.tsx";
import { SettingsButton } from "./settings-button.tsx";
import { Sheet } from "./sheet.tsx";
import { StartButton } from "./start-button.tsx";
import { StartForm } from "./start-form.tsx";
import { TerminalRail } from "./terminal-rail.tsx";
import type { RailSnapshot } from "./terminal-rail.tsx";

const SETTINGS_WIDTH = 480;

/* What one redraw shows, read from the stores once for all parts. */
export type PageSnapshot = {
  arrangement: Arrangement;
  shown: ShownViews;
  /** The board was read. */
  ready: boolean;
  sessions: SessionsSnapshot;
  /** The terminal stands beside the Overview, open or closed. */
  besideTerminal: boolean;
  /** The sessions page is open. */
  pageOpen: boolean;
  /** Null while the Control view is not closed. */
  rail: RailSnapshot | null;
};

/* `snapshot` is null until the first redraw. The others change between redraws as well. */
export type PageProps = {
  snapshot: PageSnapshot | null;
  overview: OverviewSnapshot | null;
  rowValues: RowValues;
  control: ControlSnapshot;
  bar: BarSnapshot;
  barShown: boolean;
  /** Null without a session on screen. */
  menu: MenuSnapshot | null;
  /** The Control view covers the workspace and all its notes. */
  compact: boolean;
  settingsOpen: boolean;
  startFormShown: boolean;
  timeLabels: number;
  moreBelow: MoreBelow;
  note: string;
  /** Of each handle that was on screen, the values it had last. */
  handleValues: Partial<Record<HandleId, DividerValues>>;
  onListScroll: () => void;
  onListResize: () => void;
  onBarTitle: () => void;
  onBarWheel: (event: WheelEvent) => void;
  onToggleMenu: () => void;
  onCloseMenu: () => void;
  onSettingsEscape: () => void;
  onCloseSettings: () => void;
  onOpenSettings: (opener: HTMLElement) => void;
  onOpenTerminal: () => void;
  onStartButton: () => void;
  onCloseStartForm: () => void;
  onStart: (request: StartRequest) => void;
};

export function Page(props: PageProps) {
  const { menu } = props;
  const onPhone = props.snapshot?.arrangement === "phone";
  return (
    <>
      <PhoneBar
        {...props.bar}
        hidden={!props.barShown}
        pageOpen={!!props.snapshot?.pageOpen}
        menuButton={
          onPhone &&
          menu && (
            <SessionMenuButton
              usable={menu.usable}
              onToggle={props.onToggleMenu}
            />
          )
        }
        onTitle={props.onBarTitle}
        onWheel={props.onBarWheel}
      />
      <div ref={pane} class="page-pane" id="page-pane">
        <SessionsColumn {...props} />
        <Handle
          id="sessions-handle"
          class="sessions-handle"
          label="Width of the sessions list"
          controls="sessions"
          values={props.handleValues["sessions-handle"]}
        />
        <Workspace {...props} />
      </div>
      <Sheet
        id="settings"
        label="Settings"
        fillsNarrow
        width={SETTINGS_WIDTH}
        open={props.settingsOpen}
        onEscape={props.onSettingsEscape}
        onClose={props.onCloseSettings}
      >
        <BoardSettings shortcuts={usableShortcuts(props)} />
      </Sheet>
      {onPhone && (
        <SessionMenuSheet
          menu={menu}
          terminalState={props.control.state.text}
          onClose={props.onCloseMenu}
        />
      )}
    </>
  );
}

/* Null until the board is ready, because no shortcut does anything before. */
function usableShortcuts({ snapshot, overview }: PageProps) {
  if (!snapshot?.ready) return null;
  return {
    search: !!overview?.lists?.search.canCome,
    terminal: snapshot.besideTerminal,
  };
}

const startBar = createRef<HTMLDivElement>();
const pane = createRef<HTMLDivElement>();
const scroller = createRef<HTMLDivElement>();

/* What scrolls below the bar of a phone; elsewhere it has no box. */
export function pagePane(): HTMLElement {
  if (!pane.current) throw new Error("the pane is not on the page");
  return pane.current;
}

/* The column of the workspace that holds the Overview; it scrolls by itself on a wide desk. */
export function mainScroll(): HTMLElement {
  if (!scroller.current) throw new Error("the workspace is not on the page");
  return scroller.current;
}

export function observeStartBar(observer: ResizeObserver): void {
  if (startBar.current) observer.observe(startBar.current);
}

/* On a phone the list is a page of its own with the buttons that start a session and open the
   settings at its end; elsewhere it stands at the side with the two at its head. The settings can
   be opened also while the board cannot be read. */
function SessionsColumn({
  snapshot,
  startFormShown,
  timeLabels,
  moreBelow,
  onListScroll,
  onListResize,
  onStartButton,
  onOpenSettings,
}: PageProps) {
  const paged = snapshot?.arrangement === "phone";
  const buttons = (
    <>
      <StartButton
        hidden={!snapshot?.ready}
        expanded={startFormShown}
        onPress={onStartButton}
      />
      <SettingsButton labelled={paged} onPress={onOpenSettings} />
    </>
  );
  return (
    <div class="sessions" id="sessions">
      <div ref={startBar} class="start-bar" id="start-bar" hidden={paged}>
        <h2 class="sessions-title">Sessions</h2>
        {!paged && <div class="start-bar-buttons">{buttons}</div>}
      </div>
      <SessionsList
        sessions={snapshot && snapshot.sessions}
        moreBelow={moreBelow}
        timeLabels={timeLabels}
        onScroll={onListScroll}
        onResize={onListResize}
      >
        {paged && <div class="tabs-end">{buttons}</div>}
      </SessionsList>
      {/* Nothing behind the sessions page takes the focus. */}
      <BoardWarnings
        inert={!!snapshot?.pageOpen}
        onOpenSettings={onOpenSettings}
      />
    </div>
  );
}

function Workspace({
  snapshot,
  overview,
  rowValues,
  timeLabels,
  control,
  menu,
  compact,
  note,
  handleValues,
  onToggleMenu,
  onCloseMenu,
  onOpenTerminal,
  onCloseStartForm,
  onStart,
}: PageProps) {
  const inHeader = snapshot && snapshot.arrangement !== "phone";
  const endReason = menu?.end?.reason ?? "";
  return (
    <div class="workspace" inert={!!snapshot?.pageOpen}>
      <div ref={scroller} class="main-scroll" id="main-scroll">
        <StartForm onClose={onCloseStartForm} onSubmit={onStart} />
        <Note text={note} />
        {!compact && <EndNote reason={endReason} />}
        <Overview
          overview={overview}
          menu={
            inHeader &&
            menu && (
              <SessionMenu
                menu={menu}
                onToggle={onToggleMenu}
                onClose={onCloseMenu}
              />
            )
          }
          rowValues={rowValues}
          timeLabels={timeLabels}
        />
      </div>
      <Handle
        id="divider"
        class="divider"
        label="Width of the Overview half"
        controls="app"
        values={handleValues.divider}
      />
      <ControlView {...control} endReason={compact ? endReason : ""} />
      <TerminalRail state={snapshot && snapshot.rail} onOpen={onOpenTerminal} />
    </div>
  );
}
