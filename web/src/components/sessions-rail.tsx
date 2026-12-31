/* The sessions pane's two forms of its own: the button that closes it, and the rail that stands in
   the place of the closed pane. */

import { Component, createRef } from "preact";
import type { RefObject } from "preact";

import { boardNow } from "../kept-clock.ts";
import { openDeploys, openFromList } from "../open-session.ts";
import type { PauseAllSnapshot } from "../pause-all.ts";
import type { DeploysRow } from "../rules/deploys.ts";
import { DEPLOYS } from "../rules/fragment.ts";
import { lineWords } from "../rules/line-parts.ts";
import type { RowMark } from "../rules/row-marks.ts";
import { silencedEnding, taggedEnding } from "../rules/session-tag.ts";
import { openSessionsName } from "../rules/sessions-rail.ts";
import type {
  RailSession,
  SessionsRailSnapshot,
} from "../rules/sessions-rail.ts";
import { Icon, Mark, PAUSED_SIGN, SILENCED_SIGN } from "./marks.tsx";
import { PauseAll } from "./pause-all.tsx";
import { SettingsButton } from "./settings-button.tsx";
import { StartButton } from "./start-button.tsx";

const closeButton = createRef<HTMLButtonElement>();
const openButton = createRef<HTMLButtonElement>();

export function SessionsCloseButton({ onPress }: { onPress: () => void }) {
  return (
    <button
      ref={closeButton}
      type="button"
      class="btn quiet small"
      id="sessions-close"
      aria-label="Close the sessions"
      title="Close the sessions"
      onClick={onPress}
    >
      <Icon name="sessions-close" />
    </button>
  );
}

export function focusSessionsClose(): void {
  closeButton.current?.focus({ preventScroll: true });
}

type RailProps = {
  /** Null while the board says nothing of the deploys. */
  deploys: DeploysRow | null;
  rail: SessionsRailSnapshot;
  /** The board was read. */
  ready: boolean;
  startFormShown: boolean;
  /** Null where nothing can be paused from the board. */
  pauseAll: PauseAllSnapshot | null;
  onOpen: () => void;
  onStartButton: () => void;
  onOpenSettings: (opener: HTMLElement) => void;
};

function currentId({
  deploys,
  rail,
}: Pick<RailProps, "deploys" | "rail">): string | undefined {
  if (deploys?.current) return DEPLOYS;
  return rail.sessions.find(({ current }) => current)?.id;
}

export class SessionsRail extends Component<RailProps> {
  private readonly currentButton = createRef<HTMLButtonElement>();

  override componentDidMount(): void {
    this.revealCurrent();
  }

  /* "Pause all" comes after the sessions and takes its room from them. Gives whether it comes now while
     the current session is in sight. */
  override getSnapshotBeforeUpdate(before: RailProps): boolean {
    return !before.pauseAll && !!this.props.pauseAll && this.currentInSight();
  }

  /* Otherwise only for another session: a refresh must not pull a rail that the user has scrolled. */
  override componentDidUpdate(
    before: RailProps,
    _state: unknown,
    keepsInSight: boolean,
  ): void {
    if (keepsInSight || currentId(this.props) !== currentId(before))
      this.revealCurrent();
  }

  private currentInSight(): boolean {
    const button = this.currentButton.current;
    if (!button) return false;
    const mark = button.getBoundingClientRect();
    const rail = button.parentElement!.getBoundingClientRect();
    return mark.bottom > rail.top && mark.top < rail.bottom;
  }

  private revealCurrent(): void {
    this.currentButton.current?.scrollIntoView({ block: "nearest" });
  }

  override shouldComponentUpdate(next: RailProps): boolean {
    return (
      next.ready !== this.props.ready ||
      next.startFormShown !== this.props.startFormShown ||
      JSON.stringify([next.deploys, next.rail, next.pauseAll]) !==
        JSON.stringify([
          this.props.deploys,
          this.props.rail,
          this.props.pauseAll,
        ])
    );
  }

  override render({
    deploys,
    rail,
    ready,
    startFormShown,
    pauseAll,
    onOpen,
    onStartButton,
    onOpenSettings,
  }: RailProps) {
    const name = openSessionsName(rail.waiting);
    return (
      <div class="sessions-rail" id="sessions-rail">
        <button
          ref={openButton}
          type="button"
          class="btn quiet icon-only"
          id="sessions-open"
          aria-label={name}
          title={name}
          onClick={onOpen}
        >
          <Icon name="sessions-open" />
          {rail.waiting > 0 && (
            <span class="count rail-count" aria-hidden="true">
              {rail.waiting}
            </span>
          )}
        </button>
        <nav class="rail-sessions" aria-label="Sessions">
          {deploys && (
            <DeploysButton
              deploys={deploys}
              buttonRef={deploys.current ? this.currentButton : undefined}
            />
          )}
          {rail.sessions.map((session) => (
            <RailButton
              key={session.id}
              session={session}
              buttonRef={session.current ? this.currentButton : undefined}
            />
          ))}
        </nav>
        <StartButton
          iconOnly
          hidden={!ready}
          expanded={startFormShown}
          onPress={onStartButton}
        />
        {pauseAll && <PauseAll iconOnly pauseAll={pauseAll} />}
        <SettingsButton iconOnly onPress={onOpenSettings} />
      </div>
    );
  }
}

type ButtonRef = RefObject<HTMLButtonElement | null> | undefined;

function DeploysButton({
  deploys: { parts, waiting, current },
  buttonRef,
}: {
  deploys: DeploysRow;
  buttonRef: ButtonRef;
}) {
  const words = lineWords(parts, boardNow());
  return (
    <button
      ref={buttonRef}
      type="button"
      class="rail-session"
      id="rail-tab-deploys"
      aria-label={"Deploys" + (words && ", " + words)}
      aria-current={current ? "true" : undefined}
      title={"Deploys" + (words && "\n" + words)}
      onClick={openDeploys}
    >
      <Icon name="deploys" />
      {waiting > 0 && (
        <span class="count rail-count" aria-hidden="true">
          {waiting}
        </span>
      )}
    </button>
  );
}

type RailButtonProps = { session: RailSession; buttonRef: ButtonRef };

function RailButton({ session, buttonRef }: RailButtonProps) {
  const { id, title, state, mark, current, tag, paused, silenced } = session;
  const words =
    state +
    (paused ? ", paused" : "") +
    taggedEnding(tag) +
    silencedEnding(silenced);
  return (
    <button
      ref={buttonRef}
      type="button"
      class={"rail-session" + (tag ? " tag-edge tag-" + tag : "")}
      id={"rail-tab-" + id}
      aria-label={title + ", " + words}
      aria-current={current ? "true" : undefined}
      title={title + "\n" + words}
      onClick={() => openFromList(id)}
    >
      <Mark mark={mark} />
      {silenced && <CornerSign mark={SILENCED_SIGN} corner="upper" />}
      {paused && <CornerSign mark={PAUSED_SIGN} corner="lower" />}
    </button>
  );
}

function CornerSign({
  mark,
  corner,
}: {
  mark: RowMark;
  corner: "upper" | "lower";
}) {
  return (
    <span class={"rail-sign " + corner}>
      <Mark mark={mark} />
    </span>
  );
}

export function focusSessionsOpen(): void {
  openButton.current?.focus({ preventScroll: true });
}
