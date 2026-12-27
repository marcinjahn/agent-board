/* The header above the views: which session is on screen, how it is doing and, where the page has no
   bar, the switch between its views. */

import type { ComponentChildren } from "preact";

import { barStands } from "../frame.ts";
import { NEEDS_YOU, needsWords, toReadWords } from "../marks.ts";
import type { ShownViews } from "../rules/page-layout.ts";
import * as NotificationRules from "../rules/notification-rules.ts";
import type { ShownState } from "../rules/session-state.ts";
import { ago, WIDEST_AGO } from "../rules/time-ago.ts";
import {
  displayedTitle,
  isEnded,
  reportsToRead,
  sessionShown,
  waitingCount,
} from "../sessions.ts";
import type { ListedSession } from "../sessions.ts";
import * as LayoutStore from "../stores/layout.ts";
import * as SelectionStore from "../stores/selection.ts";
import * as Views from "../views.ts";
import { NeedsBand, SignBeside, StateMark, TroubleSign } from "./marks.tsx";
import { ViewButtons } from "./view-buttons.tsx";
import type { ViewSwitch } from "./view-buttons.tsx";

type Titled = { title: string; labels: string[] };

type SessionFacts = {
  state: ShownState;
  updatedAt: string;
  /** The words of the number of reports to read; "" for none. */
  toRead: string;
};

export type HeaderContent =
  | { form: "unreadable"; why: string; ended: boolean }
  /* A starting session has reported nothing yet, so its header is its name. */
  | ({ form: "name" } & Titled)
  | ({ form: "line"; views: ViewSwitch | null } & Titled)
  | ({ form: "full"; views: ViewSwitch | null } & Titled & SessionFacts);

export type HeaderSnapshot = {
  /** The header stands in one line, as the room asks for. */
  inLine: boolean;
  /** Null hides the header. */
  content: HeaderContent | null;
};

/* The parts around the terminal are to be chosen before, since they say what form the header has. */
export function readHeader(
  session: ListedSession | null,
  shown: ShownViews,
): HeaderSnapshot {
  const form = LayoutStore.parts.value?.header ?? "none";
  return {
    inLine: form === "line",
    content: session && form !== "none" ? readContent(session, shown, form) : null,
  };
}

function readContent(
  session: ListedSession,
  shown: ShownViews,
  form: "full" | "line",
): HeaderContent {
  if (session.unreadable)
    return { form: "unreadable", why: session.unreadable, ended: isEnded(session) };
  const titled = {
    title: displayedTitle(session),
    labels: Views.labels(session, Views.registered()),
  };
  if (session.starting) return { form: "name", ...titled };
  const views =
    shown.switcher && !barStands()
      ? { sid: session.id, current: SelectionStore.view.value, waiting: waitingCount(session) }
      : null;
  if (form === "line") return { form, views, ...titled };
  return {
    form,
    views,
    ...titled,
    state: sessionShown(session),
    updatedAt: NotificationRules.str(session.updatedAt),
    toRead: toReadWords(reportsToRead(session).length),
  };
}

export function SessionHeader({ header }: { header: HeaderSnapshot | null }) {
  const content = header && header.content;
  return (
    <header class={header?.inLine ? "head line" : "head"} id="session" hidden={!!header && !content}>
      {content && <Content content={content} />}
    </header>
  );
}

function Content({ content }: { content: HeaderContent }) {
  if (content.form === "unreadable") return <Unreadable {...content} />;
  if (content.form === "name") return <Title {...content} />;
  if (content.form === "line")
    return (
      <>
        <Title {...content} />
        <Switch views={content.views} />
      </>
    );
  return <Full {...content} />;
}

function Title({ title, labels }: Titled) {
  return (
    <h1>
      {title}
      {labels.map((label) => (
        <>
          {" "}
          <span class="chip">{label}</span>
        </>
      ))}
    </h1>
  );
}

function Switch({ views }: { views: ViewSwitch | null }) {
  if (!views) return null;
  return (
    <div class="views" role="group" aria-label="View">
      <ViewButtons {...views} />
    </div>
  );
}

function Full({ views, title, labels, state, updatedAt, toRead }: Titled & SessionFacts & {
  views: ViewSwitch | null;
}) {
  const since = ago(state.since);
  const waiting = state.state === "waiting";
  return (
    <>
      <Switch views={views} />
      <div class="session-top">
        <Title title={title} labels={labels} />
        <UpdatedLabel at={updatedAt} stale={state.state === "quiet"} />
      </div>
      <StateLine>
        {waiting ? (
          <NeedsBand count={state.count}>
            <span class="state-label">{state.headerText}</span>
          </NeedsBand>
        ) : (
          <span class={("state " + state.tone).trim()}>
            <StateMark shown={state} worded />
            <span class="state-label">{state.headerText}</span>
          </span>
        )}
        {state.trouble && <TroubleSign trouble={state.trouble} />}
        {since && (
          <span class="since" data-ts={state.since} title={new Date(state.since).toLocaleString()}>
            {since}
          </span>
        )}
        {!waiting && state.count > 0 && (
          <NeedsBand count={state.count}>{needsWords(state)}</NeedsBand>
        )}
      </StateLine>
      {toRead && <p class="to-read">{toRead}</p>}
      {state.now && (
        <div class="now-line">
          <span class="caption">Now</span>
          <span class="now">{state.now}</span>
        </div>
      )}
    </>
  );
}

function StateLine({ children }: { children: ComponentChildren }) {
  return (
    <div
      class="state-line"
      data-band-words={NEEDS_YOU}
      data-widest-times={WIDEST_AGO.join("\n")}
    >
      {children}
    </div>
  );
}

function UpdatedLabel({ at, stale }: { at: string; stale: boolean }) {
  const text = ago(at);
  return (
    <span class={stale ? "ago stale" : "ago"} data-stale={stale ? "" : undefined} data-ts={at}>
      {text && "Updated " + text + (stale ? ", may be out of date" : "")}
    </span>
  );
}

function Unreadable({ why, ended }: { why: string; ended: boolean }) {
  return (
    <>
      <StateLine>
        <SignBeside tone="bad" />
        <span class="state-label">This board could not be read</span>
      </StateLine>
      <p class="goal">{"Why: " + why}</p>
      <p class="goal">
        The other sessions are not affected. The board server's log has the details.
      </p>
      <StateLine>
        {ended ? (
          <span class="chip">Session ended</span>
        ) : (
          <span class="chip accent">Claude Code is running</span>
        )}
      </StateLine>
    </>
  );
}
