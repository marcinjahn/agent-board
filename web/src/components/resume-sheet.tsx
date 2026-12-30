/* The sheet in which the user chooses where an ended session starts again. It follows the stores by
   itself. */

import type { TargetedSubmitEvent } from "preact";
import { useLayoutEffect, useRef, useState } from "preact/hooks";

import { focusIfSeen } from "../focus.ts";
import type { SessionControls, SessionLocation } from "../payloads.ts";
import { pauseOf } from "../rules/paused-and-silenced.ts";
import {
  chosenLocation,
  onlyLocationWords,
  resumeSheetStands,
  startChoiceOf,
  startRefusal,
  whatWillHappen,
} from "../rules/resume-sheet.ts";
import { opensWindow, startWayOf, windowAsked } from "../rules/start-window.ts";
import { closeResumeSheet, resumeFromSheet } from "../session-pausing.ts";
import { displayedTitle, sessionOf } from "../sessions.ts";
import { readOffer } from "../start-form.ts";
import * as ControlsStore from "../stores/session-controls.ts";
import * as StartFormStore from "../stores/start-form.ts";
import { hostHeld } from "./host-held.ts";
import { Sheet } from "./sheet.tsx";
import {
  Choice,
  chosenIn,
  OfferNotice,
  OfferUnread,
  StartFailure,
  WindowSwitch,
} from "./start-controls.tsx";

const FORM_ID = "resume-form";
/* All cage modes fit side by side in it, also in a wide font. */
const SHEET_WIDTH = 560;

export function ResumeSheet() {
  const sid = ControlsStore.resumeSheet.value;
  const session = sid ? sessionOf(sid) : undefined;
  const controls = sid ? ControlsStore.controls.value?.[sid] : undefined;
  const underWay = sid ? ControlsStore.pressesUnderWay.value[sid] : undefined;
  const refusal = startRefusal(
    sid ? ControlsStore.pressOutcomes.value[sid] : undefined,
  );
  const open = resumeSheetStands({
    session,
    controls,
    underWay: underWay === "start",
    refusal,
  });
  const offer = StartFormStore.offer.value;
  const [picked, setPicked] = useState<SessionLocation | null>(null);
  const location = controls && chosenLocation(controls, picked);
  /* A cage is not started before its modes are there to choose from. */
  const awaitsModes = location === "cage" && !offer;
  const [pickedWindow, setPickedWindow] = useState<boolean | null>(null);
  const read = offer && !("problem" in offer) ? offer : null;
  const windowChoice = read?.windowChoice ?? null;
  const openWindow = opensWindow(windowChoice, pickedWindow);
  /* Null where there is no switch, and the sheet says nothing of what may be started. */
  const way = read && windowChoice ? startWayOf(read, openWindow) : null;
  const form = useRef<HTMLFormElement>(null);
  const resume = useRef<HTMLButtonElement>(null);
  const wasOpen = useRef(false);

  useLayoutEffect(() => {
    if (sid && !open) closeResumeSheet();
  });

  useLayoutEffect(() => {
    if (open) {
      /* Read anew unless the start form holds it, as what may be started changes. */
      const held = StartFormStore.start.value.form !== "closed";
      if (!held || !offer || "problem" in offer) readOffer();
      const chosen = form.current?.querySelector<HTMLElement>(
        'input[type="radio"]:checked',
      );
      (chosen ?? resume.current)?.focus();
    } else if (wasOpen.current) {
      setPicked(null);
      setPickedWindow(null);
      /* By its id, as it stands in the header or in the bar, by the arrangement. */
      focusIfSeen(document.getElementById("control-menu"), {
        preventScroll: true,
      });
    }
    wasOpen.current = open;
  }, [open]);

  function submit(event: TargetedSubmitEvent<HTMLFormElement>): void {
    event.preventDefault();
    if (!sid) return;
    const mode = chosenIn(event.currentTarget, "resume-mode");
    const asked = windowAsked(windowChoice, openWindow);
    void resumeFromSheet(sid, startChoiceOf(location, mode, asked));
  }

  return (
    <Sheet
      id="resume-sheet"
      label="Resume session"
      open={open}
      clearOfPlaces
      width={SHEET_WIDTH}
      onClose={closeResumeSheet}
      foot={
        open && (
          <>
            <div class="start-status">
              {refusal && <StartFailure failure={refusal} role="alert" />}
            </div>
            <button
              ref={resume}
              type="submit"
              form={FORM_ID}
              class="btn primary"
              disabled={!!underWay || awaitsModes || way?.available === false}
              {...hostHeld()}
            >
              {underWay === "start" ? "Resuming…" : "Resume"}
            </button>
          </>
        )
      }
    >
      {session && controls && (
        <form
          ref={form}
          id={FORM_ID}
          class="resume-form"
          onChange={(event) =>
            setPicked(
              (chosenIn(
                event.currentTarget,
                "resume-location",
              ) as SessionLocation) || null,
            )
          }
          onSubmit={submit}
        >
          <h3 class="resume-title">{displayedTitle(session)}</h3>
          <Directory path={controls.directory} />
          <Location controls={controls} />
          {windowChoice && (
            <WindowSwitch
              id="resume-window"
              on={openWindow}
              busy={!!underWay}
              onSwitch={setPickedWindow}
            />
          )}
          {way && <OfferNotice way={way} noticeId="resume-notice" />}
          <CageModes controls={controls} location={location} />
          <p>{whatWillHappen(!!pauseOf(session))}</p>
        </form>
      )}
    </Sheet>
  );
}

function Directory({ path }: { path: string | undefined }) {
  if (!path) return null;
  return (
    <div class="start-field">
      <span class="start-label">Directory</span>
      <span class="resume-directory">{path}</span>
    </div>
  );
}

function Location({ controls }: { controls: SessionControls }) {
  const { location, locations = [] } = controls;
  const only = onlyLocationWords(locations);
  if (only) return <p>{only}</p>;
  return (
    <Choice
      name="resume-location"
      label="Session location"
      values={locations}
      chosen={chosenLocation(controls, null)}
      note={location && { value: location, text: "as it was" }}
    />
  );
}

/* The modes are on the page, and keep what was chosen, while the host is chosen. */
function CageModes({
  controls,
  location,
}: {
  controls: SessionControls;
  location: SessionLocation | undefined;
}) {
  const offer = StartFormStore.offer.value;
  if (!controls.locations?.includes("cage")) return null;
  const inCage = location === "cage";
  if (!offer) return inCage ? <p class="hint">Loading…</p> : null;
  if ("problem" in offer)
    return inCage ? <OfferUnread problem={offer.problem} /> : null;
  return (
    <Choice
      name="resume-mode"
      label="Cage mode"
      values={offer.cageModes}
      chosen={offer.cageMode}
      hidden={!inCage}
    />
  );
}
