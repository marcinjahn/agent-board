import { createRef } from "preact";

import { messageTarget } from "../message-opening.ts";
import type { OverviewMessage } from "../overview-message.ts";
import type { PauseAllSnapshot } from "../pause-all.ts";
import { AWAY_NOTE } from "../rules/host-away.ts";
import type {
  Arrangement,
  DividerValues,
  ShownViews,
} from "../rules/page-layout.ts";
import type { SessionsRailSnapshot } from "../rules/sessions-rail.ts";
import type { PlacesOnScreen } from "../session-places.ts";
import type { StartRequest } from "../start-form.ts";
import type { HandleId } from "../stores/layout.ts";
import { BoardSettings } from "./board-settings.tsx";
import { BoardWarnings } from "./board-warnings.tsx";
import { ControlView } from "./control-view.tsx";
import type { ControlSnapshot } from "./control-view.tsx";
import { DeployEntrySheet } from "./deploy-entry.tsx";
import { DeployForm } from "./deploy-form.tsx";
import { DeploysPlace } from "./deploys-place.tsx";
import { Handle } from "./handle.tsx";
import { KeyHints } from "./key-hints.tsx";
import type { UsableShortcuts } from "./key-hints.tsx";
import { EndNote, Note } from "./note.tsx";
import { OpenedRow } from "./opened-row.tsx";
import { OverviewFoot } from "./overview-foot.tsx";
import { PairSheet } from "./pair-sheet.tsx";
import { Overview } from "./overview.tsx";
import type { OverviewSnapshot } from "./overview.tsx";
import { PauseAll } from "./pause-all.tsx";
import { PhoneBar } from "./phone-bar.tsx";
import type { BarTitle } from "./phone-bar.tsx";
import { PlacesRow } from "./places-bar.tsx";
import { ResumeSheet } from "./resume-sheet.tsx";
import { ownValues } from "./row-values.ts";
import type { RowValues } from "./row-values.ts";
import {
  SessionMenu,
  SessionMenuButton,
  SessionMenuSheet,
} from "./session-menu.tsx";
import type { MenuSnapshot } from "./session-menu.tsx";
import { SessionsList } from "./sessions-list.tsx";
import type { MoreBelow, SessionsSnapshot } from "./sessions-list.tsx";
import { SessionsCloseButton, SessionsRail } from "./sessions-rail.tsx";
import { SettingsButton } from "./settings-button.tsx";
import { Sheet } from "./sheet.tsx";
import { StartButton } from "./start-button.tsx";
import { StartForm } from "./start-form.tsx";
import { TerminalRail } from "./terminal-rail.tsx";
import { UsageDetails, UsageDetailsFoot } from "./usage-details.tsx";
import { UsageLine } from "./usage-line.tsx";
import { UsageStrip } from "./usage-strip.tsx";

const SETTINGS_WIDTH = 480;
const SHORTCUTS_WIDTH = 480;
const USAGE_WIDTH = 720;

/* What one redraw shows, read from the stores once for all parts. */
export type PageSnapshot = {
  arrangement: Arrangement;
  shown: ShownViews;
  /** There is a board to show, be it the kept one. */
  ready: boolean;
  sessions: SessionsSnapshot;
  /** The terminal stands beside the Overview, open or closed. */
  besideTerminal: boolean;
  /** The sessions list is the page on screen, with no session beside it. */
  listInSight: boolean;
  /** Null while the sessions are not a rail. */
  sessionsRail: SessionsRailSnapshot | null;
  /** Null where nothing can be paused from the board. */
  pauseAll: PauseAllSnapshot | null;
  /** Null without a session on screen. */
  places: PlacesOnScreen | null;
  /** Null where the Overview is out of sight, or has nothing at its foot. */
  message: OverviewMessage | null;
};

/* `snapshot` is null until the first redraw. The others change between redraws as well. */
export type PageProps = {
  snapshot: PageSnapshot | null;
  overview: OverviewSnapshot | null;
  rowValues: RowValues;
  control: ControlSnapshot;
  /** Null without a session, or the deploys, that the bar heads. */
  barTitle: BarTitle | null;
  barShown: boolean;
  /** Null without a session on screen. */
  menu: MenuSnapshot | null;
  /** The Control view covers the workspace and all its notes. */
  compact: boolean;
  settingsOpen: boolean;
  shortcutsOpen: boolean;
  usageOpen: boolean;
  startFormShown: boolean;
  /** The on-screen keyboard is open. */
  keyboardOpen: boolean;
  /** There is, or may be, something to show of the accounts' usage or of the machine. */
  resourcesStand: boolean;
  timeLabels: number;
  moreBelow: MoreBelow;
  note: string;
  /** Of each handle that was on screen, the values it had last. */
  handleValues: Partial<Record<HandleId, DividerValues>>;
  onListScroll: () => void;
  onListResize: () => void;
  /** The foot of the Overview has another height. */
  onFootResize: () => void;
  onFootWheel: (event: WheelEvent) => void;
  /** Of the workspace's column, or of the pane that scrolls it on a phone. */
  onOverviewScroll: () => void;
  onBack: () => void;
  onBarName: () => void;
  onBarWheel: (event: WheelEvent) => void;
  onToggleMenu: () => void;
  onCloseMenu: () => void;
  onSettingsEscape: () => void;
  onCloseSettings: () => void;
  onCloseShortcuts: () => void;
  onCloseOpenedRow: () => void;
  onOpenedRowEscape: () => void;
  /** Opens the shortcuts in place of the settings. */
  onShortcutsFromSettings: () => void;
  /** Opens the pairing screen in place of the settings. */
  onPairFromSettings: () => void;
  onOpenSettings: (opener: HTMLElement) => void;
  onOpenUsage: (opener: HTMLElement) => void;
  onCloseUsage: () => void;
  onOpenTerminal: () => void;
  onOpenSessions: () => void;
  onCloseSessions: () => void;
  onStartButton: () => void;
  onCloseStartForm: () => void;
  onStart: (request: StartRequest) => void;
};

export function Page(props: PageProps) {
  const { menu } = props;
  const onPhone = props.snapshot?.arrangement === "phone";
  const onDesk = props.snapshot?.arrangement === "desk";
  const listInSight = !!props.snapshot?.listInSight;
  const places = onPhone ? props.snapshot?.places : null;
  const shortcuts = usableShortcuts(props);
  const opened = props.overview?.lists?.opened ?? null;
  return (
    <>
      <PhoneBar
        title={props.barTitle}
        hidden={!props.barShown}
        listInSight={listInSight}
        settingsButton={<SettingsButton onPress={props.onOpenSettings} />}
        menuButton={
          onPhone &&
          menu && (
            <SessionMenuButton
              usable={menu.usable}
              onToggle={props.onToggleMenu}
            />
          )
        }
        onBack={props.onBack}
        onName={props.onBarName}
        onWheel={props.onBarWheel}
      />
      <UsageStrip
        shown={onDesk && props.resourcesStand && !props.keyboardOpen}
        timeLabels={props.timeLabels}
        onOpen={props.onOpenUsage}
      />
      <div
        ref={pane}
        class="page-pane"
        id="page-pane"
        onScroll={props.onOverviewScroll}
      >
        {listInSight && props.resourcesStand && (
          <UsageLine timeLabels={props.timeLabels} onOpen={props.onOpenUsage} />
        )}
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
      {props.snapshot && places && (
        <PlacesRow
          places={places}
          target={messageTarget(props.snapshot, props.control)}
          onWheel={props.onBarWheel}
        />
      )}
      {listInSight && props.snapshot?.ready && (
        <div class="list-foot" id="list-foot" onWheel={props.onBarWheel}>
          <StartButton
            expanded={props.startFormShown}
            onPress={props.onStartButton}
          />
          {props.snapshot.pauseAll && (
            <PauseAll pauseAll={props.snapshot.pauseAll} />
          )}
        </div>
      )}
      <Sheet
        id="settings"
        label="Settings"
        fillsNarrow
        back="Sessions"
        width={SETTINGS_WIDTH}
        open={props.settingsOpen}
        onEscape={props.onSettingsEscape}
        onClose={props.onCloseSettings}
      >
        <BoardSettings
          onShortcuts={shortcuts && props.onShortcutsFromSettings}
          onPair={props.onPairFromSettings}
        />
      </Sheet>
      <Sheet
        id="shortcuts"
        label="Keyboard shortcuts"
        width={SHORTCUTS_WIDTH}
        open={props.shortcutsOpen}
        onClose={props.onCloseShortcuts}
      >
        {shortcuts && <KeyHints {...shortcuts} />}
      </Sheet>
      <Sheet
        id="usage-details"
        label="Usage and this PC"
        width={USAGE_WIDTH}
        underHead
        open={props.usageOpen}
        onClose={props.onCloseUsage}
        foot={
          props.usageOpen && <UsageDetailsFoot timeLabels={props.timeLabels} />
        }
      >
        <UsageDetails timeLabels={props.timeLabels} />
      </Sheet>
      <ResumeSheet />
      <PairSheet />
      <OpenedRow
        sid={props.overview?.lists?.sid ?? ""}
        entry={opened}
        values={ownValues(props.rowValues, opened?.key ?? "")}
        timeLabels={props.timeLabels}
        onClose={props.onCloseOpenedRow}
        onEscape={props.onOpenedRowEscape}
      />
      <DeployEntrySheet timeLabels={props.timeLabels} />
      <DeployForm />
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
export function usableShortcuts({
  snapshot,
  overview,
}: Pick<PageProps, "snapshot" | "overview">): UsableShortcuts | null {
  if (!snapshot?.ready) return null;
  const { arrangement, shown } = snapshot;
  return {
    search: !!overview?.lists?.search && overview.lists.place === "items",
    places: snapshot.places?.places ?? [],
    besideTerminal: snapshot.besideTerminal,
    controlPane: arrangement === "desk" && (shown.control || shown.controlRail),
    messageBox:
      arrangement === "desk" &&
      (snapshot.message?.form === "box" ||
        (snapshot.besideTerminal && shown.control)),
    list: arrangement !== "phone",
  };
}

const startBar = createRef<HTMLDivElement>();
const pane = createRef<HTMLDivElement>();
const scroller = createRef<HTMLDivElement>();
const column = createRef<HTMLDivElement>();
const sessionsFoot = createRef<HTMLDivElement>();

export function sessionsColumnHasFocus(): boolean {
  return !!column.current?.contains(document.activeElement);
}

/* What scrolls below the bar of a phone; side by side it has no box. */
export function pagePane(): HTMLElement {
  if (!pane.current) throw new Error("the pane is not on the page");
  return pane.current;
}

/* The column of the workspace that holds the Overview; side by side it scrolls by itself. */
export function mainScroll(): HTMLElement {
  if (!scroller.current) throw new Error("the workspace is not on the page");
  return scroller.current;
}

export function observeStartBar(observer: ResizeObserver): void {
  if (startBar.current) observer.observe(startBar.current);
}

/* Shows a part of the sessions foot by scrolling the column alone: an element's own scrollIntoView
   would move the frame and the document as well. Where the part and the foot's buttons below it fit
   in the column together, it scrolls to the foot's end. Else it scrolls just far enough for the part,
   and a part higher than the column shows its beginning. What is in sight already stays put. */
function showInColumn(part: HTMLElement): void {
  const box = column.current;
  const foot = sessionsFoot.current;
  if (!box || !foot) return;
  const { top, bottom } = part.getBoundingClientRect();
  const seen = box.getBoundingClientRect();
  const end = foot.getBoundingClientRect().bottom;
  const buttonsEnd = end - parseFloat(getComputedStyle(foot).paddingBottom);
  const withButtons = buttonsEnd - top <= seen.height;
  const above = top - seen.top;
  const below = (withButtons ? end : bottom) - seen.bottom;
  if (above >= 0 && below <= 0) return;
  /* Never past the part's beginning. */
  const by = above >= 0 || withButtons ? Math.min(below, above) : above;
  box.scrollTop += by < 0 ? Math.floor(by) : Math.ceil(by);
}

/* On a phone the list is a page of its own, and the frame around it holds the buttons that start a
   session, pause all and open the settings. Side by side it is a pane with the first at its head and
   the other two at its foot, or, closed, a rail with all three at its foot. The settings can be opened
   also while the board cannot be read. */
function SessionsColumn({
  snapshot,
  startFormShown,
  timeLabels,
  moreBelow,
  onListScroll,
  onListResize,
  onStartButton,
  onOpenSettings,
  onOpenSessions,
  onCloseSessions,
}: PageProps) {
  const paged = snapshot?.arrangement === "phone";
  const rail = snapshot?.sessionsRail;
  return (
    <div ref={column} class="sessions" id="sessions">
      <div
        ref={startBar}
        class="start-bar"
        id="start-bar"
        hidden={paged || !!rail}
      >
        <h2 class="sessions-title">Sessions</h2>
        {!paged && !rail && (
          <div class="start-bar-buttons">
            <StartButton
              hidden={!snapshot?.ready}
              expanded={startFormShown}
              onPress={onStartButton}
            />
            <SessionsCloseButton onPress={onCloseSessions} />
          </div>
        )}
      </div>
      {rail ? (
        <SessionsRail
          rail={rail}
          deploys={snapshot.sessions.deploys}
          ready={!!snapshot?.ready}
          startFormShown={startFormShown}
          pauseAll={snapshot.pauseAll}
          onOpen={onOpenSessions}
          onStartButton={onStartButton}
          onOpenSettings={onOpenSettings}
        />
      ) : (
        <SessionsList
          sessions={snapshot && snapshot.sessions}
          moreBelow={moreBelow}
          timeLabels={timeLabels}
          onScroll={onListScroll}
          onResize={onListResize}
        />
      )}
      {!rail && (!paged || snapshot?.listInSight) && (
        <BoardWarnings onOpenSettings={onOpenSettings} />
      )}
      {!paged && !rail && (
        <div ref={sessionsFoot} class="sessions-foot" id="sessions-foot">
          {snapshot?.pauseAll && (
            <PauseAll pauseAll={snapshot.pauseAll} onSaid={showInColumn} />
          )}
          <SettingsButton onPress={onOpenSettings} />
        </div>
      )}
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
  onOpenSettings,
  onOverviewScroll,
  onFootResize,
  onFootWheel,
}: PageProps) {
  const message = snapshot?.message;
  const inHeader = snapshot && snapshot.arrangement !== "phone";
  const endReason = menu?.end?.reason ?? "";
  /* The bar of a phone says it in its own words, and nobody starts the server from there. */
  const saidInBar = snapshot?.arrangement === "phone" && note === AWAY_NOTE;
  return (
    <div class="workspace">
      <div
        ref={scroller}
        class="main-scroll"
        id="main-scroll"
        onScroll={onOverviewScroll}
      >
        {snapshot?.sessionsRail && (
          <BoardWarnings folded onOpenSettings={onOpenSettings} />
        )}
        <StartForm onClose={onCloseStartForm} onSubmit={onStart} />
        <Note text={saidInBar ? "" : note} />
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
        {snapshot?.ready && <DeploysPlace timeLabels={timeLabels} />}
      </div>
      {message && (
        <OverviewFoot
          key={message.session.id}
          message={message}
          floats={snapshot.arrangement === "phone"}
          onResize={onFootResize}
          onWheel={onFootWheel}
        />
      )}
      <Handle
        id="divider"
        class="divider"
        label="Width of the reading view"
        controls="app"
        values={handleValues.divider}
      />
      <ControlView {...control} endReason={compact ? endReason : ""} />
      <TerminalRail
        closed={!!snapshot?.shown.controlRail}
        onOpen={onOpenTerminal}
      />
    </div>
  );
}
