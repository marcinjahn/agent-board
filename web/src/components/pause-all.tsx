/* The button that pauses the sessions at work, in two parts: the main one pauses the pause target and
   the arrow chooses it. With them the list to choose from, the question it asks first and the report
   of what became of it. It stands in one place at a time, which the parts around it choose. */

import { createRef } from "preact";
import { useLayoutEffect, useRef } from "preact/hooks";

import { hostReached } from "../host-reached.ts";
import {
  askToPauseAll,
  choosePauseTarget,
  closePauseTargets,
  confirmedPauseAll,
  dismissPauseAllReport,
  openPauseTargets,
  takeBackPauseAll,
} from "../pause-all.ts";
import type { PauseAllSnapshot } from "../pause-all.ts";
import type { PauseTarget } from "../rules/pause-target.ts";
import {
  CHOOSE_PAUSE_TARGET,
  noneAtWork,
  PAUSE_VERB,
  pauseAllName,
  pauseAllObject,
  pauseAllQuestion,
} from "../rules/pausing-words.ts";
import { useFittingStep } from "./fitting-step.ts";
import { hostHeld } from "./host-held.ts";
import { Icon } from "./marks.tsx";
import { focusPauseTargetList, PauseTargetList } from "./pause-target.tsx";

const whole = createRef<HTMLDivElement>();
const buttons = createRef<HTMLDivElement>();
const button = createRef<HTMLButtonElement>();
const arrow = createRef<HTMLButtonElement>();
const question = createRef<HTMLDivElement>();
const face = createRef<HTMLSpanElement>();
const number = createRef<HTMLSpanElement>();

/* What the main part shows where its room narrows: all of it, then without the verb, then the
   drawings and the number, and those closer together. */
const FACE_STEPS = ["full", "object", "number", "tight"];

const focusButton = () => button.current?.focus({ preventScroll: true });
const focusArrow = () => arrow.current?.focus({ preventScroll: true });

function closeToArrow(): void {
  closePauseTargets();
  focusArrow();
}

/* The foot of a narrow sessions list leaves words out, so the name never depends on them. */
export function PauseAll({
  pauseAll,
  iconOnly = false,
  onSaid,
}: {
  pauseAll: PauseAllSnapshot;
  /** For the rail, where the list, the question and the report have no room but in a panel beside
      it. */
  iconOnly?: boolean;
  /** Gets the list, the question or the report once it is on the page. */
  onSaid?: (part: HTMLElement) => void;
}) {
  const { target, atWork, pausing, asking, report, targets } = pauseAll;
  const name = pauseAllName(atWork, target);
  const usable = !!atWork && !pausing && hostReached();
  useFittingStep(button, face, number, FACE_STEPS);
  const drawing = (
    <>
      <Icon name="pause" />
      {target && <span class={"tag-square tag-" + target} />}
    </>
  );
  const said = (
    <>
      {targets && (
        <PauseTargetList
          entries={targets}
          chosen={target}
          opener={buttons}
          onChoose={(chosen: PauseTarget) => {
            choosePauseTarget(chosen);
            focusArrow();
          }}
          onLeft={() => void focusArrow()}
          onSaid={onSaid}
        />
      )}
      {asking && atWork !== null && (
        <Question atWork={atWork} target={target} onSaid={onSaid} />
      )}
      {report && <Report sentences={report} onSaid={onSaid} />}
    </>
  );
  return (
    <div
      ref={whole}
      class={"pause-all" + (iconOnly ? " on-rail" : "")}
      onKeyDown={(event) => {
        if (event.key !== "Escape" || !(asking || targets)) return;
        event.preventDefault();
        if (targets) closeToArrow();
        else takeBackPauseAll();
      }}
    >
      <div ref={buttons} class="pause-all-buttons">
        <button
          ref={button}
          type="button"
          class={iconOnly ? "btn quiet icon-only" : "btn small"}
          id="pause-all-open"
          aria-label={name}
          title={atWork === 0 ? noneAtWork(target) : name}
          /* Not `disabled`, which would lose the focus that comes back to it. */
          aria-disabled={usable ? undefined : "true"}
          aria-expanded={asking ? "true" : "false"}
          onClick={() => {
            closePauseTargets();
            if (!usable) return;
            if (asking) return takeBackPauseAll();
            askToPauseAll();
            /* After the drawing, which puts the focus back where it was. */
            question.current?.focus({ preventScroll: true });
          }}
          {...hostHeld()}
        >
          {iconOnly ? (
            drawing
          ) : (
            <span ref={face} class="pause-all-face">
              {drawing}
              <span class="pause-all-words">
                <span class="pause-all-verb">{PAUSE_VERB} </span>
                {pauseAllObject(target)}
              </span>{" "}
              <span ref={number} class="pause-all-number">
                {atWork === null ? "" : `(${atWork})`}
              </span>
            </span>
          )}
        </button>
        <button
          ref={arrow}
          type="button"
          class={"btn pause-target-open " + (iconOnly ? "quiet" : "small")}
          id="pause-target-open"
          aria-label={CHOOSE_PAUSE_TARGET}
          title={CHOOSE_PAUSE_TARGET}
          aria-expanded={targets ? "true" : "false"}
          onClick={() => {
            if (targets) return closeToArrow();
            openPauseTargets();
            focusPauseTargetList();
          }}
        >
          <Icon name="chevron-down" />
        </button>
      </div>
      {iconOnly
        ? (targets || asking || report) && (
            <div class="pause-all-panel">{said}</div>
          )
        : said}
    </div>
  );
}

/* Takes the focus itself and not on its first button, which a key held down would press. */
function Question({
  atWork,
  target,
  onSaid,
}: {
  atWork: number;
  target: PauseTarget;
  onSaid?: (part: HTMLElement) => void;
}) {
  useLayoutEffect(() => {
    if (question.current) onSaid?.(question.current);
    return () => {
      if (question.current?.contains(document.activeElement)) focusButton();
    };
  }, []);
  return (
    <div
      ref={question}
      class="pause-all-question"
      id="pause-all-question"
      role="group"
      tabIndex={-1}
      aria-labelledby="pause-all-asks"
      aria-describedby="pause-all-force-hint"
    >
      <p id="pause-all-asks">{pauseAllQuestion(atWork, target)}</p>
      <div class="pause-all-answers">
        <button
          type="button"
          class="btn primary small"
          onClick={() => void confirmedPauseAll(false)}
          {...hostHeld()}
        >
          Pause
        </button>
        <button
          type="button"
          class="btn small"
          onClick={() => void confirmedPauseAll(true)}
          {...hostHeld()}
        >
          Force pause
        </button>
        <button
          type="button"
          class="btn quiet small"
          onClick={takeBackPauseAll}
        >
          Cancel
        </button>
      </div>
      <p class="hint" id="pause-all-force-hint">
        Force pause tells them to wrap up now instead of finishing what they
        have in hand.
      </p>
    </div>
  );
}

function Report({
  sentences,
  onSaid,
}: {
  sentences: string[];
  onSaid?: (part: HTMLElement) => void;
}) {
  const report = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    if (report.current) onSaid?.(report.current);
  }, [sentences]);
  return (
    <div ref={report} class="pause-all-report" id="pause-all-report">
      <div role="status">
        {sentences.map((sentence) => (
          <p key={sentence}>{sentence}</p>
        ))}
      </div>
      <button
        type="button"
        class="btn small"
        onClick={() => {
          dismissPauseAllReport();
          focusButton();
        }}
      >
        Dismiss
      </button>
    </div>
  );
}

export function pauseAllHasFocus(): boolean {
  return !!whole.current?.contains(document.activeElement);
}
