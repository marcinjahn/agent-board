/* All there is to read and do on one item of the page's own lists, in the sheet that shows it by
   itself: what heads it, its content by its kind and the buttons at its foot. */

import type { ComponentChildren, TargetedEvent } from "preact";
import { useLayoutEffect, useRef } from "preact/hooks";

import {
  closeDecision,
  leaveReply,
  changeAnswer,
  saveAnswer,
  tickAction,
} from "../board-changes.ts";
import { openControlOf } from "../control-opening.ts";
import { keyOf, placeOf } from "../item-place.ts";
import type { ItemRef } from "../item-place.ts";
import { isStored } from "../overview-lists.ts";
import type {
  ItemEntry,
  MirroredEntry,
  OpenedItem,
  StoredEntry,
} from "../overview-lists.ts";
import type { Item } from "../payloads.ts";
import { loadReport } from "../report-bodies.ts";
import { deployTargetOf, itemDeploy } from "../rules/deploys.ts";
import * as ItemRules from "../rules/item-rules.ts";
import type { AnswerOption } from "../rules/item-rules.ts";
import * as MirroredItems from "../rules/mirrored-items.ts";
import type { Question } from "../rules/mirrored-items.ts";
import { isOpen, str } from "../rules/notification-rules.ts";
import {
  buttonsOf,
  endingOf,
  givenBy,
  hasAnswerField,
  kindWords,
} from "../rules/opened-item.ts";
import type { ItemButton } from "../rules/opened-item.ts";
import { heldReport, shownReport } from "../rules/read-reports.ts";
import type { ShownReport } from "../rules/read-reports.ts";
import { ago } from "../rules/time-ago.ts";
import * as DeploysStore from "../stores/deploys.ts";
import { put } from "../stores/keyed.ts";
import * as RowStore from "../stores/rows.ts";
import { DeployButton, ItemDeployState } from "./deploy-parts.tsx";
import { hostHeld } from "./host-held.ts";
import { ReportBody } from "./report-body.tsx";
import {
  AgentButton,
  AnswerButton,
  ChangeAnswerButton,
  CloseButton,
  CommandBlocks,
  Context,
  CopyTypedButton,
  DeliveryHint,
  FreeParagraph,
  IdButton,
  PullRequestChips,
  RefusalLine,
  refusalOf,
  SafeLink,
  SendAgainButton,
  Since,
} from "./row-parts.tsx";
import type { OwnValues } from "./row-values.ts";

export type ShownItem = { sid: string; opened: OpenedItem; values: OwnValues };

/* What a part of a stored item with controls of its own needs of it. */
type PartOf = {
  of: ItemRef;
  entry: StoredEntry;
  gone: boolean;
  values: OwnValues;
};

/* ---------- what heads it ---------- */

export function itemHeading(entry: ItemEntry): { kind: string; title: string } {
  if (isStored(entry))
    return { kind: kindWords(entry.item), title: str(entry.item.title) };
  const { title, questions } = MirroredItems.lines(entry.mirrored);
  /* A dialog without a title of its own is headed by its first question. */
  return {
    kind: "In the terminal",
    title: title || (questions[0]?.question ?? ""),
  };
}

export function ItemHead({ sid, opened, values }: ShownItem) {
  const { entry } = opened;
  const waits = entry.state === "needs";
  return (
    <>
      <span class={waits ? "sheet-kind waits" : "sheet-kind"}>
        {itemHeading(entry).kind}
      </span>
      {isStored(entry) && (
        <IdButton
          of={{ sid, id: entry.item.id }}
          item={entry.item}
          copied={values.copied}
        />
      )}
    </>
  );
}

/* ---------- its content ---------- */

export function ItemContent({ sid, opened, values }: ShownItem) {
  const { entry, gone } = opened;
  if (!isStored(entry)) return <DialogDetail entry={entry} />;
  const part = { of: { sid, id: entry.item.id }, entry, gone, values };
  if (entry.item.kind === "report") return <ReportDetail {...part} />;
  if (entry.item.kind === "pr") return <PullRequestDetail {...part} />;
  return isOpen(entry.item) ? (
    <OpenDetail {...part} />
  ) : (
    <FinishedDetail {...part} />
  );
}

/* A dialog open in the session's terminal, or one that just ended. It is answered there. */
function DialogDetail({ entry }: { entry: MirroredEntry }) {
  const shown = MirroredItems.lines(entry.mirrored);
  return (
    <>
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
    </>
  );
}

/* `headed` is that the question already stands as the title. */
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

/* An action, a decision, or what the session waits for by itself. */
function OpenDetail(part: PartOf) {
  const { of, entry, values } = part;
  const { item } = entry;
  const given = givenBy(item);
  const byAgent = item.kind === "action" && given.by === "agent";
  return (
    <>
      <Context item={item} />
      {item.kind !== "waiting" && (
        <FreeParagraph text={item.note} prefix="Claude: " />
      )}
      {byAgent && <FreeParagraph text={given.note} prefix="Agent: " />}
      <CommandBlocks of={of} item={item} copied={values.copied} />
      {item.kind === "action" && entry.delivery && (
        <DeliveryHint
          delivery={entry.delivery}
          given={byAgent ? "Marked done by an agent." : "Marked done."}
        />
      )}
      {item.kind === "decision" && <Answering {...part} />}
    </>
  );
}

/* What the user gave, or the ways to give it. */
function Answering(part: PartOf) {
  const { of, entry, gone, values } = part;
  const { item, delivery } = entry;
  if (delivery)
    return (
      <>
        <div class="picked">
          <b>{item.kind === "report" ? "Your reply: " : "Your answer: "}</b>
          {str(givenBy(item).answer)}
        </div>
        <DeliveryHint delivery={delivery} given="Saved." />
      </>
    );
  if (!hasAnswerField(entry)) return null;
  const options = item.kind === "decision" ? ItemRules.options(item) : [];
  return (
    <>
      {options.length > 0 && !gone && (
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
        key="form"
        of={of}
        words={answerWords(item, options.length > 0)}
        draft={values.draft}
      />
    </>
  );
}

function answerWords(item: Item, choices: boolean) {
  if (item.kind === "report")
    return { hint: "Type your reply", name: "Your reply" };
  return {
    hint: choices ? "Or type a different answer" : "Type your answer",
    name: "Your answer",
  };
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
      class={recommended ? "opt recommended" : "opt"}
      type="button"
      id={"opt-" + of.id + "-" + index}
      data-choice=""
      onClick={choose}
      {...hostHeld()}
    >
      <span class="lab">{option.label}</span>
      {option.detail && <span class="det">{option.detail}</span>}
      {recommended && <span class="chip rec">Claude recommends this</span>}
    </button>
  );
}

function formId(of: ItemRef): string {
  return "answer-" + of.id;
}

/* The field keeps what is typed by itself. The draft is only what it starts with, so that no draw
   of the page writes into it. Its button stands at the foot, see SubmitButton. */
function AnswerForm({
  of,
  words,
  draft,
}: {
  of: ItemRef;
  /** `hint` stands in the empty field. */
  words: { hint: string; name: string };
  draft: string | undefined;
}) {
  function submit(event: TargetedEvent<HTMLFormElement>): void {
    event.preventDefault();
    const text = event.currentTarget.querySelector("input")?.value.trim();
    if (text) saveAnswer(of, text);
  }
  return (
    <form class="answer" id={formId(of)} onSubmit={submit}>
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
    </form>
  );
}

function PullRequestDetail({ of, entry, values }: PartOf) {
  const { item } = entry;
  const ref = ItemRules.pullRef(item);
  const deploy = itemDeploy(item);
  return (
    <>
      <div class="row">
        <span class="ref">
          <SafeLink url={item.url} label={ref || "Open"} otherwise={ref} />
        </span>
        <PullRequestChips
          prState={item.prState}
          checks={item.checks}
          finished={ItemRules.isFinishedPr(item)}
        />
        {deploy && <ItemDeployState deploy={deploy} url={str(item.url)} />}
      </div>
      <FreeParagraph text={item.why} />
      <FreeParagraph text={item.unblocks} prefix="Unblocks: " />
      <FreeParagraph text={item.note} />
      <CommandBlocks of={of} item={item} copied={values.copied} />
    </>
  );
}

function FinishedDetail({ entry }: PartOf) {
  const { item, delivery } = entry;
  const decision = item.kind === "decision";
  return (
    <>
      <Context item={item} />
      {decision && (
        <FreeParagraph text={givenBy(item).answer} prefix="Decided: " />
      )}
      <FreeParagraph text={item.note} />
      {delivery && <DeliveryHint delivery={delivery} />}
      <Ending item={item} />
    </>
  );
}

function Ending({ item }: { item: Item }) {
  const { words, at } = endingOf(item);
  const since = at && ago(at);
  return (
    <span class="hint" data-ts={at || undefined}>
      {since ? words + " · " + since : words}
    </span>
  );
}

/* ---------- a report ---------- */

function ReportDetail(part: PartOf) {
  const { of, entry, values } = part;
  const { item, delivery } = entry;
  const open = isOpen(item);
  const onScreen = useRef<string | null>(null);
  const shown: ShownReport = open
    ? { state: "text", text: str(item.body) }
    : shownReport(heldReport(item, values.readReport), onScreen.current);
  useLayoutEffect(() => {
    onScreen.current = shown.state === "text" ? shown.text : null;
  });
  return (
    <>
      <div class="row">
        {item.tone === "warning" && (
          <span class="chip warning-mark">Warning</span>
        )}
        <Since iso={str(item.createdAt) || str(item.updatedAt)} />
      </div>
      <ReportText of={of} item={item} shown={shown} />
      {open ? (
        <Answering {...part} />
      ) : (
        <>
          <FreeParagraph text={givenBy(item).answer} prefix="Your reply: " />
          {delivery && <DeliveryHint delivery={delivery} />}
          <Ending item={item} />
        </>
      )}
    </>
  );
}

function ReportText({
  of,
  item,
  shown,
}: {
  of: ItemRef;
  item: Item;
  shown: ShownReport;
}) {
  if (shown.state === "text")
    return (
      <div class="report-text">
        <ReportBody id={"text-" + of.id} text={shown.text} />
      </div>
    );
  if (shown.state === "loading")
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
        onClick={() => loadReport(of, item)}
      >
        Try again
      </button>
    </div>
  );
}

/* ---------- its foot ---------- */

/* Null where the item has no button and nothing went wrong. What did go wrong is said here and not
   in the body, where the reader may have scrolled past it. */
export function itemFoot({
  sid,
  opened,
  values,
}: ShownItem): ComponentChildren {
  const { entry, gone } = opened;
  if (!isStored(entry))
    return entry.openable ? controlButton(sid, entry) : null;
  const buttons = buttonsOf({ ...entry, gone });
  const trouble =
    refusalOf(entry, values) ??
    (gone ? "This item is no longer on the board." : null);
  if (!buttons.length && !trouble) return null;
  const part = { of: { sid, id: entry.item.id }, entry, gone, values };
  return (
    <>
      <RefusalLine text={trouble} />
      {buttons.map((button) => (
        <FootButton key={button} button={button} {...part} />
      ))}
    </>
  );
}

function controlButton(sid: string, entry: MirroredEntry) {
  return (
    <button
      class="btn primary"
      type="button"
      id={"open-control-" + entry.mirrored.id}
      onClick={() => openControlOf(sid)}
    >
      Open Control view
    </button>
  );
}

function FootButton({
  button,
  of,
  entry,
  values,
}: PartOf & { button: ItemButton }) {
  const { item } = entry;
  const { copied } = values;
  switch (button) {
    case "save-answer":
      return <SubmitButton of={of} text="Save answer" />;
    case "send-reply":
      return <SubmitButton of={of} text="Send reply" />;
    case "leave-reply":
      return (
        <ReplyButton of={of} text="Cancel" onPress={() => leaveReply(of)} />
      );
    case "reply":
      return (
        <ReplyButton of={of} text="Reply…" onPress={() => changeAnswer(of)} />
      );
    case "got-it":
      return (
        <button
          class={entry.editing ? "btn" : "btn primary"}
          type="button"
          id={"got-" + of.id}
          onClick={() => closeDecision(of)}
          {...hostHeld()}
        >
          Got it
        </button>
      );
    case "mark-done":
      return <TickButton of={of} done />;
    case "take-back-tick":
      return <TickButton of={of} done={false} />;
    case "copy-for-agent":
      return <AgentButton of={of} copied={copied} control={entry.agent} />;
    case "change-answer":
      return <ChangeAnswerButton of={of} />;
    case "copy-answer":
      return <AnswerButton of={of} item={item} copied={copied} />;
    case "send-again":
      return <SendAgainButton of={of} />;
    case "close":
      return <CloseButton of={of} item={item} />;
    case "copy-typed":
      return <CopyTypedButton of={of} copied={copied} />;
    case "deploy":
      return <ItemDeployButton item={item} />;
  }
}

function ItemDeployButton({ item }: { item: Item }) {
  const target = deployTargetOf(item);
  return (
    <>
      <RefusalLine text={DeploysStore.refusals.value[target.url] ?? null} />
      <DeployButton target={target} />
    </>
  );
}

function SubmitButton({ of, text }: { of: ItemRef; text: string }) {
  return (
    <button
      class="btn primary"
      type="submit"
      form={formId(of)}
      id={"sub-" + of.id}
      {...hostHeld()}
    >
      {text}
    </button>
  );
}

function ReplyButton({
  of,
  text,
  onPress,
}: {
  of: ItemRef;
  text: string;
  onPress: () => void;
}) {
  return (
    <button
      class="btn quiet"
      type="button"
      id={"rep-" + of.id}
      onClick={onPress}
    >
      {text}
    </button>
  );
}

function TickButton({ of, done }: { of: ItemRef; done: boolean }) {
  return (
    <button
      class={done ? "btn primary" : "btn quiet"}
      type="button"
      id={"chk-" + of.id}
      onClick={() => tickAction(of, done)}
      {...hostHeld()}
    >
      {done ? "Mark as done" : "Mark as not done"}
    </button>
  );
}
