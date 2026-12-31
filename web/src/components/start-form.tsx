/* The form that starts a session. It draws itself again whenever its store or the parts around the
   terminal change. What the user types stays in the fields alone: they get a value only when the
   form opens and when a directory is chosen, so no redraw takes a typed text away. */

import { createRef, Fragment } from "preact";
import type {
  ComponentChildren,
  Ref,
  TargetedSubmitEvent,
  TargetedWheelEvent,
} from "preact";
import { useLayoutEffect, useRef, useState } from "preact/hooks";

import { scrollsWithin } from "../rules/page-layout.ts";
import { opensWindow, startWayOf, windowAsked } from "../rules/start-window.ts";
import { browseDirectories, closeBrowser } from "../start-form.ts";
import type { StartRequest } from "../start-form.ts";
import * as LayoutStore from "../stores/layout.ts";
import * as StartFormStore from "../stores/start-form.ts";
import type { StartOffer } from "../stores/start-form.ts";
import { DirectoryBrowser, DirectoryButton } from "./directory-browser.tsx";
import { hostHeld } from "./host-held.ts";
import {
  Choice,
  chosenIn,
  OfferNotice,
  OfferUnread,
  StartFailure,
  WindowSwitch,
} from "./start-controls.tsx";

const panel = createRef<HTMLElement>();
const directoryField = createRef<HTMLInputElement>();

type Actions = {
  onClose: () => void;
  onSubmit: (request: StartRequest) => void;
};

export function StartForm({ onClose, onSubmit }: Actions) {
  const { form, generation } = StartFormStore.start.value;
  const offer = StartFormStore.offer.value;
  const over = LayoutStore.parts.value?.form === "over";
  return (
    <section
      ref={panel}
      class={over ? "start-panel over" : "start-panel"}
      id="start-panel"
      aria-label="Start session"
      hidden={form !== "shown"}
      onWheel={keepWheel}
    >
      {form !== "closed" && (
        <Fragment key={generation}>
          {!offer ? (
            <Reading />
          ) : "problem" in offer ? (
            <Unread problem={offer.problem} onClose={onClose} />
          ) : (
            <Fields offer={offer} onClose={onClose} onSubmit={onSubmit} />
          )}
        </Fragment>
      )}
    </section>
  );
}

/* A wheel over the form that is open over the page never scrolls the page behind it. */
function keepWheel(event: TargetedWheelEvent<HTMLElement>): void {
  const { currentTarget, target, deltaY } = event;
  if (
    LayoutStore.parts.value?.form !== "over" ||
    event.ctrlKey ||
    event.metaKey ||
    !deltaY
  )
    return;
  const boxes = [];
  let at = target instanceof Element ? target : null;
  while (at) {
    if (/^(auto|scroll)$/.test(getComputedStyle(at).overflowY)) boxes.push(at);
    at = at === currentTarget ? null : at.parentElement;
  }
  if (!scrollsWithin(boxes, deltaY)) event.preventDefault();
}

/* ---------- what the form holds ---------- */

function Reading() {
  return (
    <div class="pane start-form">
      <Pane>
        <p class="hint">Loading…</p>
      </Pane>
    </div>
  );
}

function Unread({
  problem,
  onClose,
}: {
  problem: string;
  onClose: () => void;
}) {
  const close = useRef<HTMLButtonElement>(null);
  useLayoutEffect(() => focusByDefault(close.current), []);
  return (
    <div class="pane start-form">
      <Pane
        foot={
          <div class="start-actions">
            <CloseButton button={close} onClose={onClose} />
          </div>
        }
      >
        <OfferUnread problem={problem} />
      </Pane>
    </div>
  );
}

function Pane({
  foot,
  children,
}: {
  foot?: ComponentChildren;
  children: ComponentChildren;
}) {
  return (
    <>
      <div class="pane-head">
        <h2>Start a session</h2>
      </div>
      <div class="pane-body">{children}</div>
      {foot && <div class="pane-foot">{foot}</div>}
    </>
  );
}

function CloseButton({
  button,
  onClose,
}: {
  button?: Ref<HTMLButtonElement>;
  onClose: () => void;
}) {
  return (
    <button ref={button} type="button" class="btn quiet" onClick={onClose}>
      Close
    </button>
  );
}

/* From the submit until the start fails everything but the Close button is locked. */
function Fields({ offer, onClose, onSubmit }: { offer: StartOffer } & Actions) {
  const prompt = useRef<HTMLTextAreaElement>(null);
  const directoryChosen = useRef(false);
  const [location, setLocation] = useState(offer.locations[0]);
  const [pickedWindow, setPickedWindow] = useState<boolean | null>(null);
  const openWindow = opensWindow(offer.windowChoice, pickedWindow);
  const way = startWayOf(offer, openWindow);
  const browser = StartFormStore.browser.value;
  const busy = StartFormStore.course.value === "running";

  useLayoutEffect(() => focusByDefault(directoryField.current), []);

  /* Once the browser is off the page, so that the field scrolls into view where it then stands. */
  useLayoutEffect(() => {
    if (directoryChosen.current) directoryField.current?.focus();
    directoryChosen.current = false;
  });

  function choose(directory: string): void {
    if (directoryField.current) directoryField.current.value = directory;
  }

  function submit(event: TargetedSubmitEvent<HTMLFormElement>): void {
    event.preventDefault();
    const request: StartRequest = {
      directory: directoryField.current?.value.trim() ?? "",
      location: chosenIn(event.currentTarget, "start-location"),
    };
    if (request.location === "cage")
      request.mode = chosenIn(event.currentTarget, "start-mode");
    const text = prompt.current?.value ?? "";
    if (text.trim()) request.prompt = text;
    const asked = windowAsked(offer.windowChoice, openWindow);
    if (asked !== undefined) request.window = asked;
    onSubmit(request);
  }

  return (
    <>
      <form
        class="pane start-form"
        onChange={(event) =>
          setLocation(chosenIn(event.currentTarget, "start-location"))
        }
        onSubmit={submit}
      >
        <Pane
          foot={
            <>
              <div class="start-status" id="start-status" role="status">
                <Course openWindow={openWindow} />
              </div>
              <div class="start-actions">
                <button
                  type="submit"
                  class="btn primary"
                  id="start-submit"
                  disabled={busy || !way.available}
                  {...hostHeld()}
                >
                  Start
                </button>
                <CloseButton onClose={onClose} />
              </div>
            </>
          }
        >
          <OfferNotice way={way} noticeId="start-notice" />
          <fieldset class="start-fields" id="start-fields" disabled={busy}>
            <div class="start-field">
              <label class="start-label" for="start-directory">
                Directory
              </label>
              <div class="start-directory">
                <input
                  ref={directoryField}
                  type="text"
                  id="start-directory"
                  class="field"
                  autocomplete="off"
                  spellcheck={false}
                  placeholder={offer.home || undefined}
                />
                <button
                  type="button"
                  class="btn quiet"
                  aria-expanded={browser.open ? "true" : "false"}
                  aria-controls="start-browser"
                  onClick={() =>
                    browseDirectories(
                      directoryField.current?.value.trim() ?? "",
                    )
                  }
                >
                  Browse
                </button>
              </div>
            </div>
            {offer.recentDirectories.length > 0 && (
              <RecentDirectories
                directories={offer.recentDirectories}
                onChoose={(directory) => {
                  choose(directory);
                  directoryField.current?.focus();
                }}
              />
            )}
            <Choice
              name="start-location"
              label="Session location"
              values={offer.locations}
              chosen={offer.locations[0]}
            />
            {offer.windowChoice && (
              <WindowSwitch
                id="start-window"
                on={openWindow}
                onSwitch={setPickedWindow}
              />
            )}
            {/* The cage mode applies to a cage only. */}
            <Choice
              name="start-mode"
              label="Cage mode"
              values={offer.cageModes}
              chosen={offer.cageMode}
              id="start-mode-field"
              hidden={location !== "cage"}
            />
            <div class="start-field">
              <label class="start-label" for="start-prompt">
                First prompt
              </label>
              <textarea
                ref={prompt}
                id="start-prompt"
                class="field"
                rows={4}
                placeholder="First prompt (optional)"
              />
            </div>
          </fieldset>
        </Pane>
      </form>
      <DirectoryBrowser
        state={browser}
        disabled={busy}
        onUse={(directory) => {
          choose(directory);
          directoryChosen.current = true;
          closeBrowser();
        }}
      />
    </>
  );
}

function RecentDirectories({
  directories,
  onChoose,
}: {
  directories: string[];
  onChoose: (directory: string) => void;
}) {
  return (
    <div class="start-field">
      <span class="start-label" id="start-recent-label">
        Recent directories
      </span>
      <ul class="path-list" aria-labelledby="start-recent-label">
        {directories.map((directory) => (
          <li key={directory}>
            <DirectoryButton
              label={directory}
              onClick={() => onChoose(directory)}
            />
          </li>
        ))}
      </ul>
    </div>
  );
}

function Course({ openWindow }: { openWindow: boolean }) {
  const course = StartFormStore.course.value;
  if (!course) return null;
  if (course === "running")
    return (
      <p class="hint">
        {openWindow
          ? "Opening a window on the desktop…"
          : "Starting without a window…"}
      </p>
    );
  return <StartFailure failure={course.failure} output={course.output} />;
}

/* ---------- the focus ---------- */

/* With a coarse pointer the focus stays where it is: in a text field it would open the on-screen
   keyboard. */
function focusByDefault(element: HTMLElement | null): void {
  if (!matchMedia("(pointer: coarse)").matches) element?.focus();
}

export function focusStartForm(): void {
  focusByDefault(directoryField.current);
}

export function isInStartForm(node: Node | null): boolean {
  return !!panel.current && panel.current.contains(node);
}
