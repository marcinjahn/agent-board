/* What the rows of items are made of, in the page's own lists and in a custom view. */

import type { ComponentChildren } from "preact";
import { useRef } from "preact/hooks";

import { changeAnswer, closeDecision, save } from "../board-changes.ts";
import { setFold } from "../folds.ts";
import { agentControlOf, itemAt, keyOf, rowId, rowKeyOf, safeUrl } from "../item-place.ts";
import type { ItemRef } from "../item-place.ts";
import type { Item } from "../payloads.ts";
import { copyControl } from "../row-copying.ts";
import * as ItemRules from "../rules/item-rules.ts";
import type { CopyControl, Delivery } from "../rules/item-rules.ts";
import * as NotificationRules from "../rules/notification-rules.ts";
import { ago } from "../rules/time-ago.ts";
import { Icon } from "./marks.tsx";
import { useRowValues } from "./row-values.ts";
import { useTrackedRow } from "./tracked-row.ts";

const str = NotificationRules.str;

/* One list entry. Rows are the stops of the keyboard cursor, which alone changes their tab index
   from here on, see markCursor(). */
export function Row({
  of,
  number,
  class: className,
  children,
}: {
  of: ItemRef;
  number: number | string | undefined;
  class?: string;
  children: ComponentChildren;
}) {
  const ref = useRef<HTMLLIElement>(null);
  const { pointedAt } = useRowValues();
  useTrackedRow(ref, rowKeyOf(of));
  return (
    <li
      ref={ref}
      id={rowId(of.id)}
      data-item={of.id}
      data-session={of.sid}
      data-landed={pointedAt === rowKeyOf(of) ? "" : undefined}
      class={className}
      tabIndex={-1}
    >
      <span class="ord" aria-hidden="true">
        {number}
      </span>
      {children}
    </li>
  );
}

/* A row of the page's own lists, which folds to its title line. `line` is what stands there and
   `name` says in the fold button's name which item it is. A search has every item open and
   remembers nothing. `fold` is of a row that keeps by itself whether it is open. With `enterOpens`
   the Enter key on the row opens it, and closes one with a `fold`. */
export function FoldingRow({
  of,
  number,
  class: className,
  line,
  name,
  searching,
  fold,
  enterOpens = false,
  children,
}: {
  of: ItemRef;
  number: number | string;
  class?: string;
  line: ComponentChildren;
  name: string;
  searching: boolean;
  fold?: { open: boolean; turn: (open: boolean) => void };
  enterOpens?: boolean;
  children: ComponentChildren;
}) {
  const { folded } = useRowValues();
  const open = fold ? fold.open : searching || !folded[keyOf(of)];
  return (
    <Row of={of} number={number} class={className}>
      <div class="body">
        <div class="row-line">
          <div class="row-title">{line}</div>
          <button
            class="row-fold"
            type="button"
            id={"fold-" + of.id}
            aria-label={"Details of " + name}
            aria-expanded={open}
            data-enter={enterOpens && (fold || !open) ? "" : undefined}
            onClick={() => {
              if (fold) fold.turn(!open);
              else if (!searching) setFold(of, !open);
            }}
          >
            <Icon name="fold" />
          </button>
        </div>
        <div class="row-detail" hidden={!open}>
          {children}
        </div>
      </div>
    </Row>
  );
}

/* ---------- texts ---------- */

/* A paragraph of free text, its line breaks kept, behind an optional prefix on its first line. */
export function FreeParagraph({ text: value, prefix }: { text: unknown; prefix?: string }) {
  const text = ItemRules.freeText(value);
  if (!text) return null;
  return (
    <p class="why">
      {prefix && <b>{prefix}</b>}
      {text}
    </p>
  );
}

export function Context({ item }: { item: Item }) {
  return (
    <>
      <FreeParagraph text={item.why} />
      <FreeParagraph text={item.unblocks} prefix="Unblocks: " />
      <SafeLink url={item.url} label={linkName(item) || "Open"} />
    </>
  );
}

/* What the link of an item is called: the name the session gave it, else the pull request or the
   site it leads to. */
function linkName(item: Item): string {
  const site = /^https:\/\/([^/?#]+)/.exec(str(item.url));
  return str(item.linkLabel) || ItemRules.pullRef(item) || str(site?.[1]);
}

/* `otherwise` stands where `url` is not safe to follow. */
export function SafeLink({
  url,
  label,
  otherwise = null,
}: {
  url: unknown;
  label: string;
  otherwise?: string | null;
}) {
  const safe = safeUrl(url);
  return safe ? <OutsideLink href={safe} label={label} /> : <>{otherwise}</>;
}

/* `href` is known to be a web address. */
export function OutsideLink({ href, label, id }: { href: string; label: string; id?: string }) {
  return (
    <a id={id} href={href} target="_blank" rel="noopener noreferrer">
      {label}
    </a>
  );
}

/* How long ago `iso` was, with the whole time on hover; nothing where it is no time. */
export function Since({ iso }: { iso: string | null }) {
  const text = iso && ago(iso);
  if (!iso || !text) return null;
  return (
    <span class="since" data-ts={iso} title={new Date(iso).toLocaleString()}>
      {text}
    </span>
  );
}

const PR_STATE: Record<string, [tone: string, text: string]> = {
  draft: ["", "Draft"],
  open: ["accent", "Open"],
  approved: ["ok", "Approved"],
  changes_requested: ["bad", "Changes requested"],
  merged: ["merged", "Merged"],
  closed: ["bad", "Closed"],
};
const CHECKS: Record<string, [tone: string, text: string]> = {
  passing: ["ok", "Checks passing"],
  failing: ["bad", "Checks failing"],
  running: ["warn", "Checks running"],
};

export function PullRequestChips({
  prState,
  checks,
  finished,
}: {
  prState: unknown;
  checks: unknown;
  finished: boolean;
}) {
  const [tone, text] = PR_STATE[str(prState)] ?? ["", str(prState) || "Unknown"];
  const checked = finished ? undefined : CHECKS[str(checks)];
  return (
    <>
      <span class={"chip " + tone}>{text}</span>
      {checked && <span class={"chip " + checked[0]}>{checked[1]}</span>}
    </>
  );
}

/* `given` is what the user gave, said before how its delivery is doing. */
export function DeliveryHint({ delivery, given }: { delivery: Delivery; given?: string }) {
  return (
    <span class={"hint " + delivery.tone}>
      {given ? given + " " + delivery.text : delivery.text}
    </span>
  );
}

/* Where a row says why what was asked for was refused: beside its buttons, or at the answer. */
export function RefusalLine({ text, beside }: { text: string | null; beside?: boolean }) {
  return (
    <span class={beside ? "hint bad unsaved beside" : "hint bad unsaved"} hidden={!text}>
      {text}
    </span>
  );
}

/* Why the last change of the row was not saved; null for nothing. `atForm`: the row has an answer
   field with a line of its own. */
export function useRefusal(
  { key, mark }: { key: string; mark: string },
  atForm = false,
): { beside: string | null; form: string | null } {
  const unsaved = useRowValues().unsaved[key];
  if (!unsaved || unsaved.mark !== mark) return { beside: null, form: null };
  return unsaved.beside || !atForm
    ? { beside: unsaved.text, form: null }
    : { beside: null, form: unsaved.text };
}

/* ---------- copy controls ---------- */

function useCopyLabel(of: ItemRef, control: CopyControl): { text: string; name?: string } {
  const { copied } = useRowValues();
  const { text, name } = ItemRules.copyLabel(
    copied && copied.sid === of.sid ? copied.key : null,
    control,
  );
  return name ? { text, name } : { text };
}

/* A press copies what `now` gives for the item as the board has it then. */
function CopyButton({
  of,
  control,
  now,
  failure,
  class: className,
  title,
}: {
  of: ItemRef;
  control: CopyControl;
  now: (item: Item) => CopyControl | undefined;
  failure: string;
  class: string;
  title?: string;
}) {
  const label = useCopyLabel(of, control);
  return (
    <button
      class={className}
      type="button"
      id={control.key}
      title={title}
      aria-label={label.name}
      onClick={() => copyNow(of, now, failure)}
    >
      {label.text}
    </button>
  );
}

function copyNow(
  of: ItemRef,
  now: (item: Item) => CopyControl | undefined,
  failure: string,
): void {
  const item = itemAt(of);
  const control = item && now(item);
  if (control) copyControl(of.sid, control, failure);
}

export function IdButton({ of, item }: { of: ItemRef; item: Item }) {
  const control = ItemRules.idControl(item);
  const label = useCopyLabel(of, control);
  return (
    <button
      key={control.key}
      class="idc"
      type="button"
      id={control.key}
      title={control.idle.name ?? undefined}
      aria-label={label.name}
      onClick={() =>
        copyNow(of, ItemRules.idControl, "The id could not be copied to the clipboard.")
      }
    >
      <span class="idc-text">{label.text}</span>
      <Icon name="copy" />
    </button>
  );
}

export function AgentButton({ of, control }: { of: ItemRef; control: CopyControl }) {
  return (
    <CopyButton
      of={of}
      control={control}
      now={(item) => agentControlOf(of.sid, item)}
      failure="The task could not be copied to the clipboard."
      class="btn small"
      title="Copy this task as a prompt for an agent, which then marks it done here"
    />
  );
}

export function AnswerButton({ of, item }: { of: ItemRef; item: Item }) {
  return (
    <CopyButton
      of={of}
      control={ItemRules.answerControl(item)}
      now={ItemRules.answerControl}
      failure={`The ${ItemRules.givenNoun(item)} could not be copied to the clipboard.`}
      class="btn quiet"
    />
  );
}

export function CommandBlocks({ of, item }: { of: ItemRef; item: Item }) {
  return (
    <>
      {ItemRules.blockControls(item).map((control, index) => (
        <div key={control.key} class="cmd">
          <div class="cmd-head">
            {control.label && <span class="cmd-label">{control.label}</span>}
            <CopyButton
              of={of}
              control={control}
              now={(current) => ItemRules.blockControls(current)[index]}
              failure="The command could not be copied to the clipboard."
              class="btn small"
            />
          </div>
          {/* The id keeps the focus on the block when it is drawn anew. */}
          <pre id={control.key + "-text"} tabIndex={0}>
            {control.text}
          </pre>
        </div>
      ))}
    </>
  );
}

/* ---------- what is asked of the board ---------- */

type ChangeButton = { of: ItemRef; busy: boolean };

export function SendAgainButton({ of, busy }: ChangeButton) {
  return (
    <button
      class="btn quiet"
      type="button"
      id={"rsnd-" + of.id}
      disabled={busy}
      onClick={() => save(of, { sendAgain: true })}
    >
      Send again
    </button>
  );
}

export function CloseButton({ of, busy, item }: ChangeButton & { item: Item }) {
  return (
    <button
      class="btn quiet"
      type="button"
      id={"cls-" + of.id}
      disabled={busy}
      aria-label={ItemRules.closeName(item)}
      onClick={() => closeDecision(of)}
    >
      Close
    </button>
  );
}

export function ChangeAnswerButton({ of }: { of: ItemRef }) {
  return (
    <button
      class="btn quiet"
      type="button"
      id={"chg-" + of.id}
      data-choice=""
      onClick={() => changeAnswer(of)}
    >
      Change
    </button>
  );
}
