/* The rows of the page's own lists, one component for each kind of item. */

import type { TargetedEvent } from "preact";

import { save, saveAnswer } from "../board-changes.ts";
import { openControlOf } from "../control-opening.ts";
import type { MirroredEntry, StoredEntry } from "../decisions-lists.ts";
import { itemAt, keyOf, placeOf } from "../item-place.ts";
import type { ItemRef } from "../item-place.ts";
import type { Item } from "../payloads.ts";
import * as ItemRules from "../rules/item-rules.ts";
import type { AnswerOption } from "../rules/item-rules.ts";
import * as MirroredItems from "../rules/mirrored-items.ts";
import type { Question } from "../rules/mirrored-items.ts";
import * as NotificationRules from "../rules/notification-rules.ts";
import { ago } from "../rules/time-ago.ts";
import * as RowStore from "../stores/rows.ts";
import { put } from "../stores/keyed.ts";
import { Icon } from "./marks.tsx";
import {
  AgentButton,
  AnswerButton,
  ChangeAnswerButton,
  CloseButton,
  CommandBlocks,
  Context,
  DeliveryHint,
  FoldingRow,
  FreeParagraph,
  IdButton,
  PullRequestChips,
  RefusalLine,
  refusalOf,
  SafeLink,
  SendAgainButton,
} from "./row-parts.tsx";
import type { OwnValues } from "./row-values.ts";

export type RowOf<Entry> = {
  sid: string;
  entry: Entry;
  values: OwnValues;
  searching: boolean;
};

/* What a part of a row with controls of its own needs of the row. */
export type PartOf = { of: ItemRef; entry: StoredEntry; values: OwnValues };

const str = NotificationRules.str;

export function givenBy(item: Item): Record<string, unknown> {
  return item.user && typeof item.user === "object" ? { ...item.user } : {};
}

/* A dialog open in the session's terminal, or one that just ended. It is answered there, so the
   row has no controls of a stored item. */
export function MirroredRow({
  sid,
  entry,
  values,
  searching,
}: RowOf<MirroredEntry>) {
  const of = { sid, id: entry.mirrored.id };
  const shown = MirroredItems.lines(entry.mirrored);
  /* A dialog without a title of its own is headed by its first question. */
  const headline = shown.title || str(shown.questions[0]?.question);
  return (
    <FoldingRow
      of={of}
      number={entry.number}
      values={values}
      class={shown.ending.length ? "gone" : "needs"}
      line={
        <>
          <span class="chip">In the terminal</span>
          <span class="title">{headline}</span>
        </>
      }
      name={headline}
      searching={searching}
    >
      {shown.questions.map((asked, index) => (
        <AskedQuestion
          key={index}
          asked={asked}
          headed={!shown.title && index === 0}
        />
      ))}
      {shown.subagent && <p class="hint">{shown.subagent}</p>}
      {shown.ending.map((line, index) => (
        <p key={"ending-" + index} class="why">
          {line}
        </p>
      ))}
      {entry.openable && (
        <div class="row">
          <button
            class="btn"
            type="button"
            id={"open-control-" + of.id}
            data-open-control=""
            onClick={() => openControlOf(sid)}
          >
            Open Control view
          </button>
        </div>
      )}
    </FoldingRow>
  );
}

/* `headed` is that the question already stands on the title line. */
function AskedQuestion({
  asked,
  headed,
}: {
  asked: Question;
  headed: boolean;
}) {
  return (
    <div class="asked">
      {!headed && <span class="title">{asked.question}</span>}
      {asked.options.length > 0 && (
        <ul class="choices">
          {asked.options.map((option, index) => (
            <li key={index}>
              <span>{option.label}</span>
              {option.description && (
                <span class="det">{option.description}</span>
              )}
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

/* An open action or decision. */
export function QueueRow(props: RowOf<StoredEntry>) {
  return props.entry.item.kind === "decision" ? (
    <DecisionRow {...props} />
  ) : (
    <ActionRow {...props} />
  );
}

function ActionRow({ sid, entry, values, searching }: RowOf<StoredEntry>) {
  const { item, delivery } = entry;
  const of = { sid, id: item.id };
  const given = givenBy(item);
  const byAgent = given.by === "agent";
  const refusal = refusalOf(entry, values);
  /* The browser has changed the box already. It goes back to what the row is drawn from, so that
     where the press changes nothing, and no draw follows, it does not say otherwise. */
  function tickPressed(box: HTMLInputElement): void {
    const change = ItemRules.tick(itemAt(of), box.checked);
    box.checked = !!given.done;
    save(of, change);
  }
  return (
    <FoldingRow
      of={of}
      number={entry.number}
      values={values}
      class={given.done ? "handed" : "needs"}
      line={
        <>
          <span class="chip">Action</span>
          <label class="check">
            <span class="tick">
              <input
                type="checkbox"
                id={"chk-" + item.id}
                checked={!!given.done}
                onChange={(event) => tickPressed(event.currentTarget)}
              />
              <Icon name="check" />
            </span>
            <span class="title">{str(item.title)}</span>
          </label>
        </>
      }
      name={str(item.title)}
      searching={searching}
    >
      <Context item={item} />
      <ClaudeNote item={item} />
      {byAgent && <FreeParagraph text={given.note} prefix="Agent: " />}
      <CommandBlocks of={of} item={item} copied={values.copied} />
      {delivery ? (
        <>
          <div key="delivery" class="row">
            <DeliveryHint
              delivery={delivery}
              given={byAgent ? "Marked done by an agent." : "Marked done."}
            />
            {delivery.sendAgain && <SendAgainButton of={of} />}
            <RefusalLine beside text={refusal.beside} />
          </div>
          <IdButton of={of} item={item} copied={values.copied} />
        </>
      ) : (
        <div key="agent" class="row">
          <AgentButton of={of} copied={values.copied} control={entry.agent} />
          <IdButton of={of} item={item} copied={values.copied} />
        </div>
      )}
    </FoldingRow>
  );
}

function ClaudeNote({ item }: { item: Item }) {
  return <FreeParagraph text={item.note} prefix="Claude: " />;
}

function DecisionRow({ sid, entry, values, searching }: RowOf<StoredEntry>) {
  const { item, delivery } = entry;
  const of = { sid, id: item.id };
  return (
    <FoldingRow
      of={of}
      number={entry.number}
      values={values}
      class={ItemRules.handedBack(item) ? undefined : "needs"}
      line={
        <>
          <span class="chip">Decision</span>
          <span class="title">{str(item.title)}</span>
        </>
      }
      name={str(item.title)}
      searching={searching}
    >
      <Context item={item} />
      <ClaudeNote item={item} />
      <CommandBlocks of={of} item={item} copied={values.copied} />
      {delivery ? (
        <GivenAnswer of={of} entry={entry} values={values} />
      ) : (
        <AnswerControls of={of} entry={entry} values={values} />
      )}
    </FoldingRow>
  );
}

/* What the user answered to a decision or replied to a report, until the item leaves. */
export function GivenAnswer({ of, entry, values }: PartOf) {
  const { item, delivery, close } = entry;
  const refusal = refusalOf(entry, values);
  if (!delivery) return null;
  return (
    <>
      <div class="picked">
        <b>{item.kind === "report" ? "Your reply: " : "Your answer: "}</b>
        {str(givenBy(item).answer)}
      </div>
      <div class="row">
        <DeliveryHint delivery={delivery} given="Saved." />
        <AnswerButton of={of} item={item} copied={values.copied} />
        <ChangeAnswerButton of={of} />
        {delivery.sendAgain && <SendAgainButton of={of} />}
        {close && <CloseButton of={of} item={item} />}
        <IdButton of={of} item={item} copied={values.copied} />
        <RefusalLine beside text={refusal.beside} />
      </div>
    </>
  );
}

function AnswerControls({ of, entry, values }: PartOf) {
  const { item, close } = entry;
  const options = ItemRules.options(item);
  const refusal = refusalOf(entry, values, true);
  return (
    <>
      {options.length > 0 && (
        <div class="options">
          {options.map((option, index) => (
            <OptionButton
              key={index}
              of={of}
              index={index}
              option={option}
              recommended={
                !!option.label && option.label === str(item.recommended)
              }
            />
          ))}
        </div>
      )}
      <AnswerForm
        of={of}
        words={{
          hint:
            options.length > 0
              ? "Or type a different answer"
              : "Type your answer",
          name: "Your answer",
          submit: "Save answer",
        }}
        draft={values.draft}
        refusal={refusal.form}
      />
      {close ? (
        <div class="row">
          <CloseButton of={of} item={item} />
          <IdButton of={of} item={item} copied={values.copied} />
          <RefusalLine beside text={refusal.beside} />
        </div>
      ) : (
        <IdButton of={of} item={item} copied={values.copied} />
      )}
    </>
  );
}

function OptionButton({
  of,
  index,
  option,
  recommended,
}: {
  of: ItemRef;
  index: number;
  option: AnswerOption;
  recommended: boolean;
}) {
  function choose(): void {
    const { item, missing } = placeOf(of);
    /* A missing item is reported as such when the answer is saved. */
    if (missing || ItemRules.hasOption(item, index, option))
      saveAnswer(of, option.label);
  }
  return (
    <button
      class="opt"
      type="button"
      id={"opt-" + of.id + "-" + index}
      data-choice=""
      onClick={choose}
    >
      <span class="lab">{option.label}</span>
      {option.detail && <span class="det">{option.detail}</span>}
      {recommended && <span class="chip rec">Claude recommends this</span>}
    </button>
  );
}

/* The field keeps what is typed by itself. The draft is only what it starts with, so that no draw
   of the page writes into it. */
export function AnswerForm({
  of,
  words,
  draft,
  refusal,
}: {
  of: ItemRef;
  /** `hint` stands in the empty field. */
  words: { hint: string; name: string; submit: string };
  draft: string | undefined;
  refusal: string | null;
}) {
  function submit(event: TargetedEvent<HTMLFormElement>): void {
    event.preventDefault();
    const text = event.currentTarget.querySelector("input")?.value.trim();
    if (text) saveAnswer(of, text);
  }
  return (
    <form class="answer" onSubmit={submit}>
      <input
        type="text"
        class="field"
        id={"ans-" + of.id}
        data-choice=""
        placeholder={words.hint}
        aria-label={words.name}
        defaultValue={str(draft)}
        onInput={(event) =>
          put(RowStore.drafts, keyOf(of), event.currentTarget.value)
        }
      />
      <button class="btn primary" type="submit" id={"sub-" + of.id}>
        {words.submit}
      </button>
      <RefusalLine text={refusal} />
    </form>
  );
}

export function PullRequestRow({
  sid,
  entry,
  values,
  searching,
}: RowOf<StoredEntry>) {
  const { item } = entry;
  const of = { sid, id: item.id };
  const ref = ItemRules.pullRef(item);
  const finished = ItemRules.isFinishedPr(item);
  return (
    <FoldingRow
      of={of}
      number={entry.number}
      values={values}
      class={finished ? "gone brief" : "brief"}
      line={
        <>
          {!!item.title && <span class="title">{str(item.title)}</span>}
          <span class="ref">
            <SafeLink url={item.url} label={ref || "Open"} otherwise={ref} />
          </span>
          <PullRequestChips
            prState={item.prState}
            checks={item.checks}
            finished={finished}
          />
        </>
      }
      name={str(item.title) || ref}
      searching={searching}
    >
      <FreeParagraph text={item.note} />
      <CommandBlocks of={of} item={item} copied={values.copied} />
      <IdButton of={of} item={item} copied={values.copied} />
    </FoldingRow>
  );
}

export function WaitingRow({
  sid,
  entry,
  values,
  searching,
}: RowOf<StoredEntry>) {
  const { item } = entry;
  const of = { sid, id: item.id };
  return (
    <FoldingRow
      of={of}
      number={entry.number}
      values={values}
      class="brief"
      line={<span class="title">{str(item.title)}</span>}
      name={str(item.title)}
      searching={searching}
    >
      <Context item={item} />
      <CommandBlocks of={of} item={item} copied={values.copied} />
      <IdButton of={of} item={item} copied={values.copied} />
    </FoldingRow>
  );
}

export function DoneRow({ sid, entry, values, searching }: RowOf<StoredEntry>) {
  const { item, delivery } = entry;
  const of = { sid, id: item.id };
  const decision = item.kind === "decision";
  const { answer } = givenBy(item);
  const answered = decision && !!ItemRules.freeText(answer);
  const resolvedAt = str(item.resolvedAt);
  return (
    <FoldingRow
      of={of}
      number={entry.number}
      values={values}
      class="gone brief"
      line={<span class="title">{str(item.title)}</span>}
      name={str(item.title)}
      searching={searching}
    >
      {answered && <FreeParagraph text={answer} prefix="Decided: " />}
      {decision && <FreeParagraph text={item.note} />}
      {(delivery || answered) && (
        <div class="row">
          {delivery && <DeliveryHint delivery={delivery} />}
          {answered && (
            <AnswerButton of={of} item={item} copied={values.copied} />
          )}
        </div>
      )}
      {!!item.resolvedAt && (
        <span class="hint" data-ts={resolvedAt}>
          {ago(resolvedAt)}
        </span>
      )}
      <IdButton of={of} item={item} copied={values.copied} />
    </FoldingRow>
  );
}
