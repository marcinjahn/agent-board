/* The button that pauses all sessions at work, with the question it asks first and the report of what
   became of it. It stands in one place at a time, which the parts around it choose. */

import { createRef } from "preact";
import { useLayoutEffect, useRef } from "preact/hooks";

import { hostReached } from "../host-reached.ts";
import {
  askToPauseAll,
  confirmedPauseAll,
  dismissPauseAllReport,
  takeBackPauseAll,
} from "../pause-all.ts";
import type { PauseAllSnapshot } from "../pause-all.ts";
import { pauseAllName, pauseAllQuestion } from "../rules/pausing-words.ts";
import { hostHeld } from "./host-held.ts";
import { Icon } from "./marks.tsx";

const whole = createRef<HTMLDivElement>();
const button = createRef<HTMLButtonElement>();
const question = createRef<HTMLDivElement>();

const focusButton = () => button.current?.focus({ preventScroll: true });

/* The foot of a narrow sessions list hides the words by its style, so the name never depends on it. */
export function PauseAll({
  pauseAll,
  iconOnly = false,
  onSaid,
}: {
  pauseAll: PauseAllSnapshot;
  /** For the rail, where the question and the report have no room but in a panel beside it. */
  iconOnly?: boolean;
  /** Gets the question or the report once it is on the page. */
  onSaid?: (part: HTMLElement) => void;
}) {
  const { atWork, pausing, asking, report } = pauseAll;
  const name = atWork === null ? "Pause all" : pauseAllName(atWork);
  const usable = !!atWork && !pausing && hostReached();
  const said = (
    <>
      {asking && atWork !== null && (
        <Question atWork={atWork} onSaid={onSaid} />
      )}
      {report && <Report sentences={report} onSaid={onSaid} />}
    </>
  );
  return (
    <div
      ref={whole}
      class={"pause-all" + (iconOnly ? " on-rail" : "")}
      onKeyDown={(event) => {
        if (event.key !== "Escape" || !asking) return;
        event.preventDefault();
        takeBackPauseAll();
      }}
    >
      <button
        ref={button}
        type="button"
        class={iconOnly ? "btn quiet icon-only" : "btn small"}
        id="pause-all-open"
        aria-label={name}
        title={atWork === 0 ? "No session is working" : name}
        /* Not `disabled`, which would lose the focus that comes back to it. */
        aria-disabled={usable ? undefined : "true"}
        aria-expanded={asking ? "true" : "false"}
        onClick={() => {
          if (!usable) return;
          if (asking) return takeBackPauseAll();
          askToPauseAll();
          /* After the drawing, which puts the focus back where it was. */
          question.current?.focus({ preventScroll: true });
        }}
        {...hostHeld()}
      >
        <Icon name="pause" />
        {!iconOnly && (
          <>
            <span class="pause-all-words">Pause all</span>{" "}
            <span class="pause-all-number">
              {atWork === null ? "" : `(${atWork})`}
            </span>
          </>
        )}
      </button>
      {iconOnly
        ? (asking || report) && <div class="pause-all-panel">{said}</div>
        : said}
    </div>
  );
}

/* Takes the focus itself and not on its first button, which a key held down would press. */
function Question({
  atWork,
  onSaid,
}: {
  atWork: number;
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
      <p id="pause-all-asks">{pauseAllQuestion(atWork)}</p>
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
