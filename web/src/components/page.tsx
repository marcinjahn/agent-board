import type { Arrangement, ShownViews } from "../rules/page-layout.ts";
import { HandedOver } from "./handed-over.tsx";

/* What one redraw shows, read from the stores once for all parts. */
export type PageSnapshot = {
  arrangement: Arrangement;
  shown: ShownViews;
};

/* `snapshot` is null until the first redraw. */
export function Page(_props: { snapshot: PageSnapshot | null }) {
  return (
    <>
      <PhoneBar />
      <SessionsColumn />
      <HandedOver
        as="div"
        id="sessions-handle"
        class="sessions-handle"
        role="separator"
        tabindex={0}
        aria-orientation="vertical"
        aria-label="Width of the sessions list"
        aria-controls="sessions"
      />
      <Workspace />
    </>
  );
}

function PhoneBar() {
  return (
    <HandedOver as="div" class="phone-bar" id="phone-bar" hidden>
      <button
        type="button"
        class="bar-title"
        id="sessions-switch"
        aria-expanded="false"
        aria-controls="tabs"
        aria-labelledby="bar-name"
        aria-describedby="bar-state bar-others"
      >
        <span class="bar-lead" id="bar-lead"></span>
        <span class="bar-text">
          <span class="bar-name" id="bar-name"></span>
          <span class="bar-state" id="bar-state" hidden>
            <span id="bar-mark" aria-hidden="true"></span>
            <span class="bar-label" id="bar-label"></span>
          </span>
        </span>
        <span class="bar-others" id="bar-others"></span>
      </button>
      <div class="views" id="bar-views" role="group" aria-label="View"></div>
      <button
        type="button"
        class="btn quiet"
        id="control-menu"
        aria-label="Session menu"
        aria-expanded="false"
        aria-controls="control-bar"
      ></button>
    </HandedOver>
  );
}

function SessionsColumn() {
  return (
    <div class="sessions" id="sessions">
      <HandedOver as="div" class="start-bar" id="start-bar" hidden>
        <h2 class="sessions-title">Sessions</h2>
        <button
          type="button"
          class="btn small"
          id="start-open"
          aria-expanded="false"
          aria-controls="start-panel"
        >
          New session
        </button>
      </HandedOver>
      <HandedOver as="nav" class="tabs" id="tabs" aria-label="Sessions" hidden>
        <div class="tab-list" id="tab-list"></div>
        <button type="button" class="tabs-more" id="tabs-more" hidden></button>
      </HandedOver>
      <SessionsFoot />
    </div>
  );
}

function SessionsFoot() {
  return (
    <div class="sessions-foot">
      <HandedOver as="details" class="key-hints" id="key-hints" hidden>
        <summary id="key-hints-summary">Keyboard shortcuts</summary>
        <p class="keys" id="key-list"></p>
      </HandedOver>
      <HandedOver as="div" class="notify" id="notify" hidden />
      <HandedOver as="p" class="reach" id="reach" hidden />
      <HandedOver as="div" class="phone-panel" id="phone-panel" hidden />
      <HandedOver as="div" class="reach-warnings" id="reach-warnings" hidden />
    </div>
  );
}

function Workspace() {
  return (
    <div class="workspace">
      <HandedOver as="div" class="main-scroll" id="main-scroll">
        <HandedOver
          as="section"
          class="start-panel"
          id="start-panel"
          aria-label="Start session"
          hidden
        />
        <HandedOver as="p" class="note" id="note" role="status" hidden />
        <HandedOver as="main" id="app">
          <div class="main-column" id="main-views">
            <header class="head" id="session"></header>
          </div>
          <div class="main-column" id="main-items" hidden></div>
        </HandedOver>
      </HandedOver>
      <HandedOver
        as="div"
        id="divider"
        class="divider"
        role="separator"
        tabindex={0}
        aria-orientation="vertical"
        aria-label="Width of the Decisions half"
        aria-controls="app"
      />
      <ControlView />
      <TerminalRail />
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

function TerminalRail() {
  return (
    <HandedOver
      as="section"
      class="terminal-rail"
      id="terminal-rail"
      aria-label="Control view, closed"
      hidden
    >
      <button
        type="button"
        class="btn"
        id="terminal-open"
        aria-label="Open the terminal"
        title="Open the terminal"
      ></button>
      <span class="rail-state" id="rail-state"></span>
      <span class="rail-label">Terminal closed</span>
    </HandedOver>
  );
}
