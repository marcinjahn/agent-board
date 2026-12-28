/* The header above the views: which session is on screen, how it is doing and, where the page has no
   bar, the switch between its views and the session's menu. */

import type { ComponentChildren } from "preact";

import { barStands } from "../frame.ts";
import { countWords, toReadAfter, WIDEST_BAND_WORDS } from "../marks.ts";
import type { ShownViews } from "../rules/page-layout.ts";
import * as NotificationRules from "../rules/notification-rules.ts";
import type { ShownState } from "../rules/session-state.ts";
import { ago, WIDEST_AGO } from "../rules/time-ago.ts";
import { displayedTitle, isEnded, sessionShown } from "../sessions.ts";
import type { ListedSession } from "../sessions.ts";
import * as LayoutStore from "../stores/layout.ts";
import * as SelectionStore from "../stores/selection.ts";
import * as Views from "../views.ts";
import { NeedsBand, SignBeside, StateMark, TroubleSign } from "./marks.tsx";
import { ViewButtons } from "./view-buttons.tsx";
import type { ViewSwitch } from "./view-buttons.tsx";

type Titled = { title: string; labels: string[] };

/* Of a header that has no line for the state. */
type EndingFact = { ending: boolean };

type SessionFacts = {
  state: ShownState;
  updatedAt: string;
};

/* The session's menu with its button, which stands at the end of a row of the header. */
type WithMenu = { menu: ComponentChildren };

export type HeaderContent =
  | { form: "unreadable"; why: string; ended: boolean }
  /* A starting session has reported nothing yet, so its header is its name. */
  | ({ form: "name" } & Titled & EndingFact)
  | ({ form: "line"; views: ViewSwitch | null } & Titled & EndingFact)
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
    content:
      session && form !== "none" ? readContent(session, shown, form) : null,
  };
}

function readContent(
  session: ListedSession,
  shown: ShownViews,
  form: "full" | "line",
): HeaderContent {
  if (session.unreadable)
    return {
      form: "unreadable",
      why: session.unreadable,
      ended: isEnded(session),
    };
  const titled = {
    title: displayedTitle(session),
    labels: Views.labels(session, Views.registered()),
  };
  const state = sessionShown(session);
  const ending = state.state === "ending";
  if (session.starting) return { form: "name", ending, ...titled };
  const views =
    shown.switcher && !barStands()
      ? { sid: session.id, current: SelectionStore.view.value, waiting: state }
      : null;
  if (form === "line") return { form, views, ending, ...titled };
  return {
    form,
    views,
    ...titled,
    state,
    updatedAt: NotificationRules.str(session.updatedAt),
  };
}

export function SessionHeader({
  header,
  menu,
}: { header: HeaderSnapshot | null } & WithMenu) {
  const content = header && header.content;
  return (
    <header
      class={header?.inLine ? "head line" : "head"}
      id="session"
      hidden={!!header && !content}
    >
      {content && <Content content={content} menu={menu} />}
    </header>
  );
}

function Content({ content, menu }: { content: HeaderContent } & WithMenu) {
  if (content.form === "unreadable")
    return <Unreadable {...content} menu={menu} />;
  if (content.form === "name")
    return (
      <HeadTop menu={menu}>
        <div class="session-top">
          <Title {...content} />
          <EndingLabel ending={content.ending} />
        </div>
      </HeadTop>
    );
  if (content.form === "line")
    return (
      <>
        <Title {...content} />
        <EndingLabel ending={content.ending} />
        <Switch views={content.views} />
        {menu}
      </>
    );
  return <Full {...content} menu={menu} />;
}

/* The row that names the session, with the menu at its end. */
function HeadTop({
  menu,
  children,
}: { children: ComponentChildren } & WithMenu) {
  return (
    <div class="head-top">
      {children}
      {menu}
    </div>
  );
}

function EndingLabel({ ending }: EndingFact) {
  return ending ? <span class="end-status">Ending…</span> : null;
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

function Full({
  views,
  title,
  labels,
  state,
  updatedAt,
  menu,
}: Titled &
  SessionFacts &
  WithMenu & {
    views: ViewSwitch | null;
  }) {
  const since = ago(state.since);
  const waiting = state.state === "waiting";
  const { lead, toRead } = countWords(state);
  /* Beside a state the reports have two places, of which the header's width shows one or none. */
  const placedByWidth = waiting ? "" : toRead;
  return (
    <>
      {views && (
        <div class="view-row">
          <Switch views={views} />
          {menu}
        </div>
      )}
      <HeadTop menu={!views && menu}>
        <div class="session-top">
          <Title title={title} labels={labels} />
          <UpdatedLabel at={updatedAt} stale={state.state === "quiet"} />
        </div>
      </HeadTop>
      <StateLine>
        {waiting ? (
          <NeedsBand counted={state}>
            <span class="state-label">{lead}</span>
            {toReadAfter(toRead)}
          </NeedsBand>
        ) : (
          <span class={("state " + state.tone).trim()}>
            <StateMark shown={state} worded />
            <span class="state-label">{state.headerText}</span>
          </span>
        )}
        {state.trouble && <TroubleSign trouble={state.trouble} />}
        {(since || placedByWidth) && (
          <span class="state-time">
            {since && (
              <span
                class="since"
                data-ts={state.since}
                title={new Date(state.since).toLocaleString()}
              >
                {since}
              </span>
            )}
            {placedByWidth && (
              <span class="read-by-time">
                {since ? toReadAfter(toRead) : toRead}
              </span>
            )}
          </span>
        )}
        {!waiting && state.count > 0 && (
          <NeedsBand counted={state}>
            {lead}
            {placedByWidth && (
              <span class="read-in-band">{toReadAfter(toRead)}</span>
            )}
          </NeedsBand>
        )}
      </StateLine>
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
      data-band-words={WIDEST_BAND_WORDS.narrow}
      data-wide-band-words={WIDEST_BAND_WORDS.wide}
      data-widest-times={WIDEST_AGO.join("\n")}
    >
      {children}
    </div>
  );
}

function UpdatedLabel({ at, stale }: { at: string; stale: boolean }) {
  const text = ago(at);
  return (
    <span
      class={stale ? "ago stale" : "ago"}
      data-stale={stale ? "" : undefined}
      data-ts={at}
    >
      {text && "Updated " + text + (stale ? ", may be out of date" : "")}
    </span>
  );
}

function Unreadable({
  why,
  ended,
  menu,
}: { why: string; ended: boolean } & WithMenu) {
  return (
    <>
      <HeadTop menu={menu}>
        <StateLine>
          <SignBeside tone="bad" />
          <span class="state-label">This board could not be read</span>
        </StateLine>
      </HeadTop>
      <p class="goal">{"Why: " + why}</p>
      <p class="goal">
        The other sessions are not affected. The board server's log has the
        details.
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
