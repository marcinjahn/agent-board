/* What the user changes on the board: the items of the rows, the session archived and the
   notice of its start dismissed. */

import { refresh } from "./board-reading.ts";
import { outlineOf } from "./decisions-lists.ts";
import { rowElement } from "./components/tracked-row.ts";
import { keyOf, placeOf, rowKeyOf } from "./item-place.ts";
import type { ItemRef } from "./item-place.ts";
import { drawRowValues, setNote } from "./page.tsx";
import { keepPlace } from "./place.ts";
import { redraw, requestRedraw } from "./redraw.ts";
import { rowsOf } from "./rules/list-outline.ts";
import * as NotificationRules from "./rules/notification-rules.ts";
import { chooseSession } from "./selected-session.ts";
import { postJson } from "./server.ts";
import * as BoardStore from "./stores/board.ts";
import * as DrawingStore from "./stores/drawing.ts";
import { drop, put } from "./stores/keyed.ts";
import * as RowStore from "./stores/rows.ts";
import * as SelectionStore from "./stores/selection.ts";

const NOT_SAVED = "That change was not saved. Try again.";

type Patch =
  | { done: boolean }
  | { answer: string }
  | { close: true }
  | { sendAgain: true };

/* `sentence` is what the server says of it, "" for nothing. */
class Refused extends Error {
  constructor(
    readonly status: number,
    readonly sentence: string,
  ) {
    super("HTTP " + status);
  }
}

/* `settle` is run once the board that has the change is read. */
async function send(path: string, body: unknown, settle?: () => void): Promise<void> {
  const response = await postJson(path, body);
  if (response.ok) return refresh(settle);
  const said: unknown = await response.json().catch(() => null);
  const error = said && typeof said === "object" && "error" in said ? said.error : null;
  throw new Refused(response.status, NotificationRules.str(error));
}

/* Writes what the user asks of a row's item. `saved`, if given, is run once it is written. */
export function save(of: ItemRef, patch: Patch, saved?: () => void): void {
  /* Where the row says why it was not: beside the button pressed, or at the answer field. */
  const beside = "close" in patch || "sendAgain" in patch;
  const { item, missing } = placeOf(of);
  if (missing || !item) {
    showGone(of, missing ?? "item", beside);
    return;
  }
  const key = keyOf(of);
  if (RowStore.writing.value[key]) return;
  put(RowStore.writing, key, true);
  /* An item that is answered is shown open. */
  drop(RowStore.folded, key);
  requestRedraw();
  send("sessions/" + of.sid + "/items/" + item.id + "/user", patch, () => {
    drop(RowStore.writing, key);
    setNote("");
    if (saved) saved();
  }).catch((error: unknown) => {
    keepPlace(() => {
      drop(RowStore.writing, key);
      requestRedraw();
      const refusal = error instanceof Refused ? error : null;
      if (refusal?.status === 404) showGone(of, "session or item", beside);
      else
        showUnsaved(
          of,
          (refusal?.status === 409 && refusal.sentence) || NOT_SAVED,
          beside,
        );
    });
  });
}

/* Until the answer is saved the draft is kept and the focus stays in the form, which holds the
   redraw back, so a refused answer is still there to be sent again or copied. */
export function saveAnswer(of: ItemRef, answer: string): void {
  const key = keyOf(of);
  const draft = RowStore.drafts.value[key];
  save(of, { answer }, () => {
    drop(RowStore.editing, key);
    if (RowStore.drafts.value[key] === draft) drop(RowStore.drafts, key);
    const row = rowElement(key);
    if (row?.contains(document.activeElement)) row.focus({ preventScroll: true });
  });
}

/* Closes a decision without an answer, or a report as read. */
export function closeDecision(of: ItemRef): void {
  save(of, { close: true }, () => drop(RowStore.editing, keyOf(of)));
}

export function changeAnswer(of: ItemRef): void {
  put(RowStore.editing, keyOf(of), true);
  redraw();
}

/* The field for a reply to a report, which keeps what was typed when it is left. */
export function openReply(of: ItemRef): void {
  changeAnswer(of);
  answerForm(of)?.querySelector("input")?.focus();
}

export function leaveReply(of: ItemRef): void {
  drop(RowStore.editing, keyOf(of));
  redraw();
}

/* `what` the board no longer has. The redraw that waits for the focus to leave the answer's form
   takes the row away, and with it what was typed. */
function showGone(of: ItemRef, what: string, beside: boolean): void {
  const form = answerForm(of);
  const typing =
    !!form &&
    form.contains(document.activeElement) &&
    !!form.querySelector("input")?.value.trim();
  const text =
    "Not saved: this " +
    what +
    " is no longer on the board." +
    (typing ? " Copy your text before you leave this field." : "");
  showUnsaved(of, text, beside);
  if (typing) RowStore.copyAdvice.value = { of, text };
}

function answerForm(of: ItemRef): HTMLElement | null {
  return rowElement(keyOf(of))?.querySelector<HTMLElement>(".answer") ?? null;
}

/* Takes the advice to copy an answer away once its field is left, or gone with its session. */
export function dropCopyAdvice(): void {
  const advice = RowStore.copyAdvice.value;
  if (!advice || answerForm(advice.of)?.contains(document.activeElement)) return;
  RowStore.copyAdvice.value = null;
  keepPlace(() => {
    drop(RowStore.unsaved, keyOf(advice.of));
    if (BoardStore.note.value === advice.text) setNote("");
    drawRowValues();
  });
}

/* Says why a change was not saved, also in the row where it has a line for it, since the note may be
   out of sight. The browser ticks a checkbox before anything is written; the draw that ends
   keepPlace() puts it back to what the row was drawn from. */
function showUnsaved(of: ItemRef, text: string, beside: boolean): void {
  const key = rowKeyOf(of);
  const lists = DrawingStore.lists.value;
  const row = lists && rowsOf(outlineOf(lists)).find((shown) => shown.key === key);
  keepPlace(() => {
    setNote(text);
    if (row) put(RowStore.unsaved, key, { text, beside, mark: row.mark });
  });
}

/* ---------- the notice of a start ---------- */

/* It goes at once, and stays away from boards read before the server knew. */
export function dismissWindowNotice(sid: string): void {
  put(RowStore.noticesDismissed, sid, true);
  redraw();
  send("sessions/" + sid + "/window-notice", { dismissed: true }, () => {
    drop(RowStore.noticesDismissed, sid);
    setNote("");
  }).catch(() => {
    keepPlace(() => {
      drop(RowStore.noticesDismissed, sid);
      setNote(NOT_SAVED);
      requestRedraw();
    });
  });
}

/* ---------- archiving ---------- */

export function askToArchive(sid: string): void {
  SelectionStore.confirmArchive.value = sid;
  redraw();
}

export function keepSession(): void {
  SelectionStore.confirmArchive.value = null;
  redraw();
}

export function archive(sid: string): void {
  send("sessions/" + sid + "/archived", { archived: true })
    .then(() => {
      SelectionStore.sid.value = null;
      chooseSession();
      requestRedraw();
    })
    .catch(() => setNote("Could not archive this session. Try again."));
}
