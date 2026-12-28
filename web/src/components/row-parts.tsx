/* What is shown of an item, in the row of a custom view and where it is open by itself. */

import type { ComponentChildren } from "preact";
import { useRef } from "preact/hooks";

import { changeAnswer, closeDecision, save } from "../board-changes.ts";
import {
  agentControlOf,
  itemAt,
  keyOf,
  rowId,
  rowKeyOf,
  safeUrl,
} from "../item-place.ts";
import type { ItemRef } from "../item-place.ts";
import type { Item } from "../payloads.ts";
import { copyControl } from "../row-copying.ts";
import * as ItemRules from "../rules/item-rules.ts";
import type { CopyControl, Delivery } from "../rules/item-rules.ts";
import * as NotificationRules from "../rules/notification-rules.ts";
import { checksWords, pullStateWords } from "../rules/row-lines.ts";
import { ago } from "../rules/time-ago.ts";
import * as RowStore from "../stores/rows.ts";
import { Icon } from "./marks.tsx";
import type { OwnValues } from "./row-values.ts";
import { useTrackedRow } from "./tracked-row.ts";

const str = NotificationRules.str;

/* An item's row in a custom view. Rows are the stops of the keyboard cursor, which alone changes
   their tab index from here on, see markCursor(). */
export function Row({
  of,
  number,
  values,
  class: className,
  children,
}: {
  of: ItemRef;
  number: number | string | undefined;
  values: OwnValues;
  class?: string;
  children: ComponentChildren;
}) {
  const ref = useRef<HTMLLIElement>(null);
  useTrackedRow(ref, rowKeyOf(of));
  return (
    <li
      ref={ref}
      id={rowId(of.id)}
      data-item={of.id}
      data-session={of.sid}
      data-landed={values.pointedAt ? "" : undefined}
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

/* ---------- texts ---------- */

/* A paragraph of free text, its line breaks kept, behind an optional prefix on its first line. */
export function FreeParagraph({
  text: value,
  prefix,
}: {
  text: unknown;
  prefix?: string;
}) {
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
export function OutsideLink({
  href,
  label,
  id,
}: {
  href: string;
  label: string;
  id?: string;
}) {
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

export function PullRequestChips({
  prState,
  checks,
  finished,
}: {
  prState: unknown;
  checks: unknown;
  finished: boolean;
}) {
  const [tone, text] = pullStateWords(prState);
  const checked = finished ? null : checksWords(checks);
  return (
    <>
      <span class={"chip " + tone}>{text}</span>
      {checked && <span class={"chip " + checked[0]}>{checked[1]}</span>}
    </>
  );
}

/* `given` is what the user gave, said before how its delivery is doing. */
export function DeliveryHint({
  delivery,
  given,
}: {
  delivery: Delivery;
  given?: string;
}) {
  return (
    <span class={"hint " + delivery.tone}>
      {given ? given + " " + delivery.text : delivery.text}
    </span>
  );
}

/* Where a row says why what was asked for was refused: beside its buttons, or at the answer. */
export function RefusalLine({
  text,
  beside,
}: {
  text: string | null;
  beside?: boolean;
}) {
  return (
    <span
      class={beside ? "hint bad unsaved beside" : "hint bad unsaved"}
      hidden={!text}
    >
      {text}
    </span>
  );
}

/* Why the last change of the row was not saved; null for nothing. `atForm`: the row has an answer
   field with a line of its own. */
export function refusalOf(
  { mark }: { mark: string },
  { unsaved }: Pick<OwnValues, "unsaved">,
  atForm = false,
): { beside: string | null; form: string | null } {
  if (!unsaved || unsaved.mark !== mark) return { beside: null, form: null };
  return unsaved.beside || !atForm
    ? { beside: unsaved.text, form: null }
    : { beside: null, form: unsaved.text };
}

/* ---------- copy controls ---------- */

/* `copied` is the control of the row copied last. */
function copyLabel(
  copied: string | null,
  control: CopyControl,
): { text: string; name?: string } {
  const { text, name } = ItemRules.copyLabel(copied, control);
  return name ? { text, name } : { text };
}

/* A press copies what `now` gives for the item as the board has it then. */
function CopyButton({
  of,
  copied,
  control,
  now,
  failure,
  class: className,
  title,
}: {
  of: ItemRef;
  copied: string | null;
  control: CopyControl;
  now: (item: Item) => CopyControl | undefined;
  failure: string;
  class: string;
  title?: string;
}) {
  const label = copyLabel(copied, control);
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
  if (control) copyControl(of, control, failure);
}

type CopyOf = { of: ItemRef; item: Item; copied: string | null };

export function IdButton({ of, item, copied }: CopyOf) {
  const control = ItemRules.idControl(item);
  const label = copyLabel(copied, control);
  return (
    <button
      key={control.key}
      class="idc"
      type="button"
      id={control.key}
      title={control.idle.name ?? undefined}
      aria-label={label.name}
      onClick={() =>
        copyNow(
          of,
          ItemRules.idControl,
          "The id could not be copied to the clipboard.",
        )
      }
    >
      <span class="idc-text">{label.text}</span>
      <Icon name="copy" />
    </button>
  );
}

export function AgentButton({
  of,
  copied,
  control,
}: {
  of: ItemRef;
  copied: string | null;
  control: CopyControl;
}) {
  return (
    <CopyButton
      of={of}
      copied={copied}
      control={control}
      now={(item) => agentControlOf(of.sid, item)}
      failure="The task could not be copied to the clipboard."
      class="btn"
      title="Copy this task as a prompt for an agent, which then marks it done here"
    />
  );
}

export function AnswerButton({ of, item, copied }: CopyOf) {
  return (
    <CopyButton
      of={of}
      copied={copied}
      control={ItemRules.answerControl(item)}
      now={ItemRules.answerControl}
      failure={`The ${ItemRules.givenNoun(item)} could not be copied to the clipboard.`}
      class="btn quiet"
    />
  );
}

/* Copies what is typed for an item that the board no longer has. */
export function CopyTypedButton({
  of,
  copied,
}: {
  of: ItemRef;
  copied: string | null;
}) {
  const control = (text: string): CopyControl => ({
    key: "cpt-" + of.id,
    text,
    idle: { text: "Copy your text", name: null },
  });
  return (
    <button
      class="btn primary"
      type="button"
      id={control("").key}
      onClick={() =>
        copyControl(
          of,
          control(RowStore.drafts.value[keyOf(of)] ?? ""),
          "Your text could not be copied to the clipboard.",
        )
      }
    >
      {copyLabel(copied, control("")).text}
    </button>
  );
}

export function CommandBlocks({ of, item, copied }: CopyOf) {
  return (
    <>
      {ItemRules.blockControls(item).map((control, index) => (
        <div key={control.key} class="cmd">
          <div class="cmd-head">
            {control.label && <span class="cmd-label">{control.label}</span>}
            <CopyButton
              of={of}
              copied={copied}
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

export function SendAgainButton({ of }: { of: ItemRef }) {
  return (
    <button
      class="btn quiet"
      type="button"
      id={"rsnd-" + of.id}
      onClick={() => save(of, { sendAgain: true })}
    >
      Send again
    </button>
  );
}

export function CloseButton({ of, item }: { of: ItemRef; item: Item }) {
  return (
    <button
      class="btn quiet"
      type="button"
      id={"cls-" + of.id}
      aria-label={ItemRules.closeName(item)}
      onClick={() => closeDecision(of)}
    >
      Close item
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
