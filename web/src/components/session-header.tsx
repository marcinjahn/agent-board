/* The header above the places: which session is on screen, how it is doing and, where the page has no
   bar, the switch between its places and the session's menu. */

import type { ComponentChildren } from "preact";

import { barStands, drawnAs } from "../frame.ts";
import { countWords, toReadAfter, WIDEST_BAND_WORDS } from "../marks.ts";
import * as NotificationRules from "../rules/notification-rules.ts";
import { overviewPlace } from "../rules/places.ts";
import type { ShownState } from "../rules/session-state.ts";
import { ago, WIDEST_AGO } from "../rules/time-ago.ts";
import { placesOnScreen } from "../session-places.ts";
import type { PlacesOnScreen } from "../session-places.ts";
import {
  displayedTitle,
  isEnded,
  sessionShown,
  whyNoTerminal,
} from "../sessions.ts";
import type { ListedSession } from "../sessions.ts";
import * as LayoutStore from "../stores/layout.ts";
import * as Views from "../views.ts";
import { NeedsBand, SignBeside, StateMark, TroubleSign } from "./marks.tsx";
import { PlaceSwitch } from "./place-switch.tsx";

type Titled = { title: string; labels: string[] };

type SessionFacts = {
  state: ShownState;
  updatedAt: string;
};

type Places = {
  /** Null where there is nothing to switch between. */
  places: PlacesOnScreen | null;
};

/* The session's menu with its button, which stands at the end of a row of the header. */
type WithMenu = { menu: ComponentChildren };

export type HeaderContent =
  | { form: "unreadable"; why: string; ended: boolean }
  /* A starting session has reported nothing yet, so its header is its name. */
  | ({ form: "name"; ending: boolean } & Titled)
  | ({
      form: "full";
      /** Why no Control view stands beside the Overview, or "". */
      noTerminal: string;
    } & Places &
      Titled &
      SessionFacts);

export type HeaderSnapshot = {
  /** Null hides the header. */
  content: HeaderContent | null;
};

/* The parts around the terminal are to be chosen before, since they say whether there is a
   header. */
export function readHeader(session: ListedSession | null): HeaderSnapshot {
  const header = LayoutStore.parts.value?.header ?? "none";
  return {
    content: session && header !== "none" ? readContent(session) : null,
  };
}

function readContent(session: ListedSession): HeaderContent {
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
  if (session.starting)
    return { form: "name", ending: state.state === "ending", ...titled };
  return {
    form: "full",
    places: switchedPlaces(session),
    noTerminal: drawnAs("desk") ? whyNoTerminal(session) : "",
    ...titled,
    state,
    updatedAt: NotificationRules.str(session.updatedAt),
  };
}

/* The terminal stands beside the Overview, so only the places of the Overview take turns. */
function switchedPlaces(session: ListedSession): PlacesOnScreen | null {
  if (barStands()) return null;
  const all = placesOnScreen(session);
  const places = all.places.filter((place) => place !== "control");
  return places.length > 1
    ? { ...all, places, current: overviewPlace(all.current) }
    : null;
}

export function SessionHeader({
  header,
  menu,
}: { header: HeaderSnapshot | null } & WithMenu) {
  const content = header && header.content;
  return (
    <header class="head" id="session" hidden={!!header && !content}>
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
          {content.ending && <span class="end-status">Ending…</span>}
        </div>
      </HeadTop>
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

function Full({
  places,
  noTerminal,
  title,
  labels,
  state,
  updatedAt,
  menu,
}: { noTerminal: string } & Places & Titled & SessionFacts & WithMenu) {
  const since = ago(state.since);
  const waiting = state.state === "waiting";
  const { lead, toRead } = countWords(state);
  /* Beside a state the reports have two places, of which the header's width shows one or none. */
  const placedByWidth = waiting ? "" : toRead;
  return (
    <>
      <HeadTop menu={menu}>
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
      {noTerminal && <p class="no-terminal">{noTerminal}</p>}
      {places && <PlaceSwitch {...places} />}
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
  const time = ago(at);
  const label = (words: string) =>
    "Updated " + words + (stale ? ", may be out of date" : "");
  return (
    <span
      class={stale ? "ago stale" : "ago"}
      data-stale={stale ? "" : undefined}
      data-ts={at}
      data-widest={WIDEST_AGO.map(label).join("\n")}
    >
      {time && label(time)}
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
