/* The rows of the reports that a session wrote to the user: unread ones, and those among the finished
   items. */

import { useLayoutEffect, useRef } from "preact/hooks";

import { closeDecision, leaveReply, openReply } from "../board-changes.ts";
import type { StoredEntry } from "../decisions-lists.ts";
import { showWholeReport } from "../folds.ts";
import { keyOf } from "../item-place.ts";
import type { ItemRef } from "../item-place.ts";
import type { Item } from "../payloads.ts";
import { keepPlace } from "../place.ts";
import { turnReport } from "../report-bodies.ts";
import * as NotificationRules from "../rules/notification-rules.ts";
import { heldReport } from "../rules/read-reports.ts";
import type { ReadReport } from "../rules/read-reports.ts";
import { AnswerForm, givenBy, GivenAnswer } from "./item-rows.tsx";
import type { RowOf } from "./item-rows.tsx";
import { ReportBody } from "./report-body.tsx";
import {
  DeliveryHint,
  FoldingRow,
  FreeParagraph,
  IdButton,
  RefusalLine,
  Since,
  useRefusal,
} from "./row-parts.tsx";
import { useRowValues } from "./row-values.ts";

const str = NotificationRules.str;

/* The lines of a report that its row shows at first. */
const FIRST_LINES = 6;

function ReportLine({ item }: { item: Item }) {
  return (
    <>
      {item.tone === "warning" && <span class="chip warning-mark">Warning</span>}
      <span class="title">{str(item.title)}</span>
      <Since iso={str(item.createdAt) || str(item.updatedAt)} />
    </>
  );
}

export function UnreadReportRow({ sid, entry, searching }: RowOf<StoredEntry>) {
  const { item, delivery } = entry;
  const of = { sid, id: item.id };
  return (
    <FoldingRow
      of={of}
      number={entry.number}
      line={<ReportLine item={item} />}
      name={str(item.title)}
      searching={searching}
      enterOpens
    >
      <ReportText of={of} text={str(item.body)} />
      {delivery ? <GivenAnswer of={of} entry={entry} /> : <ReportControls of={of} entry={entry} />}
    </FoldingRow>
  );
}

function ReportControls({ of, entry }: { of: ItemRef; entry: StoredEntry }) {
  const { item, writing, editing } = entry;
  const refusal = useRefusal(entry, editing);
  return (
    <>
      {editing && (
        <AnswerForm
          of={of}
          words={{ hint: "Type your reply", name: "Your reply", submit: "Send reply" }}
          busy={writing}
          refusal={refusal.form}
        />
      )}
      <div class="row">
        <button
          class="btn"
          type="button"
          id={"got-" + of.id}
          disabled={writing}
          onClick={() => closeDecision(of)}
        >
          Got it
        </button>
        <button
          class="btn quiet"
          type="button"
          id={"rep-" + of.id}
          disabled={writing}
          onClick={() => (editing ? leaveReply(of) : openReply(of))}
        >
          {editing ? "Cancel" : "Reply…"}
        </button>
        <IdButton of={of} item={item} />
        <RefusalLine beside text={refusal.beside} />
      </div>
    </>
  );
}

/* ---------- the first lines of a report ---------- */

/* How much of the text is cut off depends on the width, so it is measured: at every draw, before the
   place on the page is settled, and whenever the text changes its height by itself. What that says
   is written to the elements at once, since another draw would come after the place is settled. */
function ReportText({ of, text }: { of: ItemRef; text: string }) {
  const whole = !!useRowValues().wholeReports[keyOf(of)];
  const box = useRef<HTMLDivElement>(null);
  const button = useRef<HTMLButtonElement>(null);

  function measure(): void {
    if (box.current && button.current && box.current.offsetHeight)
      button.current.hidden = !cutOff(box.current, whole);
  }

  useLayoutEffect(measure);
  useLayoutEffect(() => {
    const content = box.current?.firstElementChild;
    if (!content) return undefined;
    const observer = new ResizeObserver(() => {
      if (box.current && button.current && button.current.hidden === exceeds(box.current))
        keepPlace(measure);
      else measure();
    });
    observer.observe(content);
    return () => observer.disconnect();
  }, [whole]);

  return (
    <>
      <div
        ref={box}
        class="report-text"
        data-report=""
        style={{ maxHeight: whole ? "none" : FIRST_LINES + "lh" }}
      >
        <ReportBody id={"text-" + of.id} text={text} />
      </div>
      <button
        ref={button}
        class="btn quiet show-all"
        type="button"
        id={"more-" + of.id}
        data-enter=""
        aria-expanded={whole}
        onClick={() => showWholeReport(of, !whole)}
      >
        {whole ? "Show less" : "Show all"}
      </button>
    </>
  );
}

/* Whether the text is longer than its first lines, however much of it is shown. */
function exceeds(box: HTMLElement): boolean {
  const content = box.firstElementChild as HTMLElement;
  return content.offsetHeight > FIRST_LINES * parseFloat(getComputedStyle(box).lineHeight) + 1;
}

/* Takes what is out of sight out of the tab order, and says whether there is more than the first
   lines. */
function cutOff(box: HTMLElement, whole: boolean): boolean {
  const more = exceeds(box);
  const { bottom } = box.getBoundingClientRect();
  for (const part of box.querySelectorAll<HTMLElement>("a, [tabindex]"))
    part.inert = more && !whole && part.getBoundingClientRect().top >= bottom - 1;
  return more;
}

/* ---------- a report that was read ---------- */

/* One line until the user opens it. A search does not open it, since that would fetch every report
   found. */
export function ReadReportRow({ sid, entry }: RowOf<StoredEntry>) {
  const { item, delivery } = entry;
  const of = { sid, id: item.id };
  const held = heldReport(item, useRowValues().readReports[keyOf(of)]);
  const open = !!held?.open;
  return (
    <FoldingRow
      of={of}
      number={entry.number}
      class="gone brief"
      line={<ReportLine item={item} />}
      name={str(item.title)}
      searching={false}
      fold={{ open, turn: (opened) => turnReport(of, opened) }}
      enterOpens
    >
      {held && <FetchedBody of={of} held={held} />}
      <FreeParagraph text={givenBy(item).answer} prefix="Your reply: " />
      {delivery && <DeliveryHint delivery={delivery} />}
    </FoldingRow>
  );
}

function FetchedBody({ of, held }: { of: ItemRef; held: ReadReport }) {
  if (held.body !== null)
    return (
      <div class="report-text" data-report="">
        <ReportBody id={"text-" + of.id} text={held.body} />
      </div>
    );
  if (held.asked)
    return (
      <p class="hint" role="status">
        Loading…
      </p>
    );
  return (
    <div class="row">
      <span class="hint bad">The report could not be loaded.</span>
      <button
        class="btn quiet"
        type="button"
        id={"load-" + of.id}
        onClick={() => turnReport(of, true)}
      >
        Try again
      </button>
    </div>
  );
}
