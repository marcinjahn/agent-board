/* The sessions pane's two forms of its own: the button that closes it, and the rail that stands in
   the place of the closed pane. */

import { Component, createRef } from "preact";
import type { RefObject } from "preact";

import { openFromList } from "../open-session.ts";
import { openSessionsName } from "../rules/sessions-rail.ts";
import type {
  RailSession,
  SessionsRailSnapshot,
} from "../rules/sessions-rail.ts";
import { Icon } from "./marks.tsx";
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
  rail: SessionsRailSnapshot;
  /** The board was read. */
  ready: boolean;
  startFormShown: boolean;
  onOpen: () => void;
  onStartButton: () => void;
  onOpenSettings: (opener: HTMLElement) => void;
};

function currentId(rail: SessionsRailSnapshot): string | undefined {
  return rail.sessions.find(({ current }) => current)?.id;
}

export class SessionsRail extends Component<RailProps> {
  private readonly currentButton = createRef<HTMLButtonElement>();

  override componentDidMount(): void {
    this.revealCurrent();
  }

  /* Only for another session: a refresh must not pull a rail that the user has scrolled. */
  override componentDidUpdate(before: RailProps): void {
    if (currentId(this.props.rail) !== currentId(before.rail))
      this.revealCurrent();
  }

  private revealCurrent(): void {
    this.currentButton.current?.scrollIntoView({ block: "nearest" });
  }

  override shouldComponentUpdate(next: RailProps): boolean {
    return (
      next.ready !== this.props.ready ||
      next.startFormShown !== this.props.startFormShown ||
      JSON.stringify(next.rail) !== JSON.stringify(this.props.rail)
    );
  }

  override render({
    rail,
    ready,
    startFormShown,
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
        <SettingsButton iconOnly onPress={onOpenSettings} />
      </div>
    );
  }
}

type RailButtonProps = {
  session: RailSession;
  buttonRef: RefObject<HTMLButtonElement | null> | undefined;
};

function RailButton({ session, buttonRef }: RailButtonProps) {
  const { id, title, state, mark, current } = session;
  return (
    <button
      ref={buttonRef}
      type="button"
      class="rail-session"
      id={"rail-tab-" + id}
      aria-label={title + ", " + state}
      aria-current={current ? "true" : undefined}
      title={title + "\n" + state}
      onClick={() => openFromList(id)}
    >
      <span class={"grouped-mark " + mark.tone}>
        <Icon name={mark.drawing} />
      </span>
    </button>
  );
}

export function focusSessionsOpen(): void {
  openButton.current?.focus({ preventScroll: true });
}
