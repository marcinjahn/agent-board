/* The header above the places: which session is on screen, how it is doing and, where the page has no
   bar, the session's menu and the row of tabs for its places. Where the bar heads the page it names
   the session and its state, so the header holds only what the bar does not say. */

import { createRef } from "preact";
import type { ComponentChildren } from "preact";
import { useLayoutEffect } from "preact/hooks";

import { focusIfSeen } from "../focus.ts";
import { barStands, drawnAs } from "../frame.ts";
import { HUB_LABEL, isDeployHub } from "../rules/deploys.ts";
import { keptAge } from "../rules/host-away.ts";
import type { LinePart } from "../rules/line-parts.ts";
import { overviewPlace } from "../rules/places.ts";
import type { RowMark } from "../rules/row-marks.ts";
import type { ShownState, Trouble } from "../rules/session-state.ts";
import { taggedWords } from "../rules/session-tag.ts";
import type { SessionTag } from "../rules/session-tag.ts";
import { partsWithoutRunningTimes } from "../rules/state-parts.ts";
import { resumeSession } from "../session-pausing.ts";
import { placesOnScreen } from "../session-places.ts";
import type { PlacesOnScreen } from "../session-places.ts";
import { sessionStanding } from "../session-standing.ts";
import type { SessionStanding } from "../session-standing.ts";
import {
  controlState,
  displayedTitle,
  isEnded,
  sessionShown,
  silenceShown,
  tagShown,
  whyNoTerminal,
} from "../sessions.ts";
import type { ListedSession } from "../sessions.ts";
import * as KeptBoardStore from "../stores/kept-board.ts";
import * as LayoutStore from "../stores/layout.ts";
import * as Views from "../views.ts";
import { useCopy } from "./copy-state.ts";
import { hostHeld } from "./host-held.ts";
import { CutParts, LineParts } from "./line-parts.tsx";
import { Mark, NoticeContent, SignBeside, SilencedBell } from "./marks.tsx";
import { PlaceTabs } from "./place-tabs.tsx";
import { HeadFigure } from "./session-figure.tsx";

type Titled = {
  title: string;
  labels: string[];
  tag: SessionTag | null;
  silenced: boolean;
};

type SessionFacts = {
  sid: string;
  ended: boolean;
  state: ShownState;
  mark: RowMark;
  standing: SessionStanding;
};

type Places = {
  /** What the row of tabs shows, null where there is no row. */
  places: PlacesOnScreen | null;
};

type Headed = {
  /** The bar of the page names the session and its state. */
  underBar: boolean;
};

/* The session's menu with its button, which stands at the end of a row of the header. */
type WithMenu = { menu: ComponentChildren };

export type HeaderContent = Headed &
  (
    | { form: "unreadable"; why: string; ended: boolean }
    /* A starting session has reported nothing yet, so its header is its name. */
    | ({ form: "name"; ending: boolean } & Titled)
    | ({
        form: "full";
        /** Why no Control view stands beside the Overview, or "". */
        noTerminal: string;
      } & Places &
        Titled &
        SessionFacts)
  );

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
  const underBar = barStands();
  if (session.unreadable)
    return {
      form: "unreadable",
      underBar,
      why: session.unreadable,
      ended: isEnded(session),
    };
  const titled = {
    title: displayedTitle(session),
    labels: [
      ...(isDeployHub(session) ? [HUB_LABEL] : []),
      ...Views.labels(session, Views.registered()),
    ],
    tag: tagShown(session),
    silenced: silenceShown(session),
  };
  const state = sessionShown(session);
  if (session.starting)
    return {
      form: "name",
      underBar,
      ending: state.state === "ending",
      ...titled,
    };
  const standing = sessionStanding(session, state);
  return {
    form: "full",
    underBar,
    places: tabbedPlaces(session),
    /* While the room of "Resume" is held, the button may still tell of the end. */
    noTerminal:
      drawnAs("desk") &&
      !standing.holdsResumeRoom &&
      !saysEnd(session, standing)
        ? whyNoTerminal(session)
        : "",
    ...titled,
    sid: session.id,
    ended: isEnded(session),
    state,
    mark: standing.mark,
    standing,
  };
}

/* Whether what stands of the resuming tells already that the session has ended. */
export function saysEnd(
  session: ListedSession,
  standing: SessionStanding,
): boolean {
  return (
    !session.live &&
    controlState(session) === "ended" &&
    (standing.resumable || !!standing.why)
  );
}

/* The terminal stands beside the Overview, so only the places of the Overview take turns. */
function tabbedPlaces(session: ListedSession): PlacesOnScreen | null {
  if (barStands()) return null;
  const all = placesOnScreen(session);
  const places = all.places.filter((place) => place !== "control");
  return places.length > 1
    ? { ...all, places, current: overviewPlace(all.current) }
    : null;
}

/* Whether the header draws the row of tabs. */
export function hasPlaceTabs({ content }: HeaderSnapshot): boolean {
  return content?.form === "full" && content.places !== null;
}

const head = createRef<HTMLElement>();
const resumeButton = createRef<HTMLButtonElement>();
const copyButton = createRef<HTMLButtonElement>();

/* Under a bar the header can be left with nothing to say and off the page. The button of the session's
   menu then stands in the bar. */
function focusAfterResume(): void {
  const options = { preventScroll: true };
  if (focusIfSeen(resumeButton.current ?? copyButton.current, options)) return;
  head.current?.setAttribute("tabindex", "-1");
  if (focusIfSeen(head.current, options)) return;
  leaveHead();
  focusIfSeen(document.getElementById("control-menu"), options);
}

/* The header can have the focus only while it does: otherwise each click on it would take the focus,
   and with it the keys that scroll the page. A window that is left keeps its focus for later. */
function leaveHead(): void {
  if (document.activeElement !== head.current)
    head.current?.removeAttribute("tabindex");
}

export function SessionHeader({
  header,
  menu,
}: { header: HeaderSnapshot | null } & WithMenu) {
  const content = header && header.content;
  /* Read before the draw, which may take the button away. */
  const resumeHadFocus =
    resumeButton.current !== null &&
    resumeButton.current === document.activeElement;
  useLayoutEffect(() => {
    if (resumeHadFocus && document.activeElement === document.body)
      focusAfterResume();
  });
  return (
    <header
      ref={head}
      class="head"
      id="session"
      hidden={!!header && !content}
      onBlur={leaveHead}
    >
      {content && <Content content={content} menu={menu} />}
    </header>
  );
}

function Content({ content, menu }: { content: HeaderContent } & WithMenu) {
  if (content.form === "unreadable")
    return <Unreadable {...content} menu={menu} />;
  if (content.form === "name")
    return content.underBar ? (
      <QuietLine labels={content.labels} />
    ) : (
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

function Title({ title, labels, tag, silenced }: Titled) {
  return (
    <h1>
      {title}
      {silenced && (
        <>
          {" "}
          <SilencedBell />
        </>
      )}
      {labels.map((label) => (
        <>
          {" "}
          <span class="chip">{label}</span>
        </>
      ))}
      {tag && (
        <>
          {" "}
          <span class="session-tag" role="img" aria-label={taggedWords(tag)}>
            <span class={"tag-square tag-" + tag} />
            {tag}
          </span>
        </>
      )}
    </h1>
  );
}

/* The one line under the bar, and nothing where there is nothing to say. */
function QuietLine({
  labels,
  children,
}: {
  labels: string[];
  children?: ComponentChildren;
}) {
  if (!labels.length && !children) return null;
  return (
    <div class="head-quiet">
      {labels.map((label) => (
        <span class="chip">{label}</span>
      ))}
      {children}
    </div>
  );
}

function StateLabel({ parts }: { parts: LinePart[] }) {
  return (
    <span class="state-label">
      <LineParts parts={parts} />
    </span>
  );
}

/* What is said over the kept board, in the room that the state takes with its times after the first
   read, so that nothing moves then. */
function InRoomOfState({
  parts,
  children,
}: {
  parts: LinePart[];
  children: ComponentChildren;
}) {
  return (
    <span class="state-held">
      <span class="state-room">
        <LineParts parts={parts} />
      </span>
      {children}
    </span>
  );
}

/* What went wrong with the session. */
function TroubleWords({ text, tone }: Trouble) {
  return (
    <span class={"head-trouble " + tone}>
      <NoticeContent tone={tone}>{text}</NoticeContent>
    </span>
  );
}

/* A new button for each session, so that a tap meant for one cannot hit another. */
function ResumeButton({ sid, underWay }: { sid: string; underWay: boolean }) {
  return (
    <button
      key={sid}
      ref={resumeButton}
      type="button"
      class="btn small"
      id="head-resume"
      aria-disabled={underWay ? "true" : undefined}
      onClick={() => {
        if (!underWay) void resumeSession(sid);
      }}
      {...hostHeld()}
    >
      Resume
    </button>
  );
}

/* Laid out as the button is, neither seen nor reachable. */
function ResumeRoom() {
  return (
    <button
      type="button"
      class="btn small resume-room"
      aria-hidden="true"
      inert
    >
      Resume
    </button>
  );
}

function IdToCopy({ id }: { id: string }) {
  const [said, copy] = useCopy(id);
  return (
    <div class="session-id">
      <code>{id}</code>
      <button
        ref={copyButton}
        type="button"
        class="btn small"
        id="session-id-copy"
        aria-label={said === "copied" ? "Copied" : "Copy the session's id"}
        onClick={copy}
      >
        {said === "copied" ? "Copied" : "Copy"}
      </button>
      {said === "failed" && (
        <span class="pause-reason" role="alert">
          The id could not be copied to the clipboard.
        </span>
      )}
    </div>
  );
}

/* The open menu says what became of a press under the entry that was pressed. */
function PressNotes({ notes }: { notes: string[] }) {
  if (LayoutStore.menuOpen.value) return null;
  return (
    <>
      {notes.map((note) => (
        <p key={note} class="pause-reason" role="alert">
          {note}
        </p>
      ))}
    </>
  );
}

function Full({
  underBar,
  places,
  noTerminal,
  title,
  labels,
  tag,
  silenced,
  sid,
  ended,
  state,
  mark,
  standing,
  menu,
}: Headed & { noTerminal: string } & Places &
  Titled &
  SessionFacts &
  WithMenu) {
  const {
    parts,
    controlled,
    resumable,
    holdsResumeRoom,
    underWay,
    why,
    idToCopy,
    notes,
  } = standing;
  const trouble = state.trouble && <TroubleWords {...state.trouble} />;
  const resume = resumable ? (
    <ResumeButton sid={sid} underWay={underWay} />
  ) : (
    holdsResumeRoom && <ResumeRoom />
  );
  const age = keptAge(KeptBoardStore.drawnFrom.value);
  const keptParts = age ? partsWithoutRunningTimes(parts) : null;
  const stateMark = <Mark id="session-mark" mark={mark} />;
  return (
    <>
      {underBar ? (
        <QuietLine labels={labels}>
          {/* The bar says the state itself, and has no room for more. */}
          {controlled || resumable || holdsResumeRoom || why ? (
            <>
              {keptParts ? (
                <InRoomOfState parts={parts}>
                  <StateLabel parts={keptParts} />
                </InRoomOfState>
              ) : (
                <StateLabel parts={parts} />
              )}
              {trouble}
              {resume}
            </>
          ) : (
            trouble
          )}
        </QuietLine>
      ) : (
        <>
          <HeadTop menu={menu}>
            <div class="session-top">
              <Title
                title={title}
                labels={labels}
                tag={tag}
                silenced={silenced}
              />
            </div>
          </HeadTop>
          <div class="state-line">
            {keptParts ? (
              <InRoomOfState parts={parts}>
                <span class="state-kept">
                  <span class="state-said">
                    {stateMark}
                    <span class="state-label">
                      <CutParts parts={keptParts} />
                    </span>
                  </span>
                  <span class="state-age" title={age}>
                    {age}
                  </span>
                </span>
              </InRoomOfState>
            ) : (
              <span class="state-said">
                {stateMark}
                <StateLabel parts={parts} />
              </span>
            )}
            <HeadFigure sid={sid} ended={ended} />
            {trouble}
            {resume}
          </div>
        </>
      )}
      {why && <p class="no-terminal">{why}</p>}
      {idToCopy && <IdToCopy key={idToCopy} id={idToCopy} />}
      <PressNotes notes={notes} />
      {state.result && (
        <div class="result-line">
          <span class="caption">Result</span>
          <span class="result">{state.result}</span>
        </div>
      )}
      {noTerminal && <p class="no-terminal">{noTerminal}</p>}
      {places && <PlaceTabs {...places} />}
    </>
  );
}

function Unreadable({
  underBar,
  why,
  ended,
  menu,
}: Headed & { why: string; ended: boolean } & WithMenu) {
  const heading = (
    <div class="state-line">
      <SignBeside tone="bad" />
      <span class="state-label">This board could not be read</span>
    </div>
  );
  return (
    <>
      {underBar ? heading : <HeadTop menu={menu}>{heading}</HeadTop>}
      <p class="goal">{"Why: " + why}</p>
      <p class="goal">
        The other sessions are not affected. The board server's log has the
        details.
      </p>
      {/* The bar says of an ended session that it is over; of a running one it says nothing. */}
      {!(underBar && ended) && (
        <div class="state-line">
          {ended ? (
            <span class="chip">Session ended</span>
          ) : (
            <span class="chip accent">Claude Code is running</span>
          )}
        </div>
      )}
    </>
  );
}
