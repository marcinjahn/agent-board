/* What the user changes on the board: the items of the rows, the session archived or tagged and the
   notice of its start dismissed. */

import { refresh } from "./board-reading.ts";
import {
  isInAnswerForm,
  isInOpenedRow,
  showAnswerField,
} from "./components/opened-row.tsx";
import { confirmEnd } from "./end-session.ts";
import { hostReached } from "./host-reached.ts";
import { itemAt, keyOf, placeOf, rowKeyOf } from "./item-place.ts";
import type { ItemRef } from "./item-place.ts";
import { showNeedsYouCount } from "./needs-you.ts";
import { closeOpenedRow, closeOpenedRowWith, openRow } from "./opened-row.ts";
import { markOf, outlineOf } from "./overview-lists.ts";
import type { OpenedItem } from "./overview-lists.ts";
import {
  closeSessionMenu,
  drawRowValues,
  drawTogether,
  setNote,
} from "./page.tsx";
import { keepPlace } from "./place.ts";
import { redraw, redrawItem, requestRedraw } from "./redraw.ts";
import * as ItemRules from "./rules/item-rules.ts";
import { rowsOf } from "./rules/list-outline.ts";
import * as NotificationRules from "./rules/notification-rules.ts";
import type { Patch } from "./rules/pending-change.ts";
import type { SessionTag } from "./rules/session-tag.ts";
import { chooseSession, readItems, selectNone } from "./selected-session.ts";
import { postJson } from "./server.ts";
import { needsYouCount, sessionOf, tagShown } from "./sessions.ts";
import * as BoardStore from "./stores/board.ts";
import * as DrawingStore from "./stores/drawing.ts";
import { drop, put } from "./stores/keyed.ts";
import * as OpenedStore from "./stores/opened.ts";
import * as RowStore from "./stores/rows.ts";
import * as SelectionStore from "./stores/selection.ts";

const NOT_SAVED = "That change was not saved. Try again.";

/* `sentence` is what the server says of it, "" for nothing. */
class Refused extends Error {
  constructor(
    readonly status: number,
    readonly sentence: string,
  ) {
    super("HTTP " + status);
  }
}

/* What the server answers to a write that it took is left unused on purpose. Drawing it would be a
   second way to end a pending change, beside the read of a board: a board read before the write
   could still arrive after it and turn the row back, and a tick that the session took back in the
   meantime would be hidden by it. The number of the read covers all of that, and nobody waits for
   that read, because the row is drawn already. */
async function send(path: string, body: unknown): Promise<void> {
  const response = await postJson(path, body);
  if (response.ok) return;
  const said: unknown = await response.json().catch(() => null);
  const error =
    said && typeof said === "object" && "error" in said ? said.error : null;
  throw new Refused(response.status, NotificationRules.str(error));
}

/* Reads the board that has a change just written. When that fails the change is saved all the same,
   and the next poll brings its board. */
function readWritten(settle?: () => void): Promise<void> {
  return refresh(settle).catch(() => {});
}

/* Draws the item's row and every number that follows from it. Offline the title counts nothing. */
function drawItem(of: ItemRef): void {
  readItems();
  redrawItem(of);
  if (hostReached()) showNeedsYouCount(needsYouCount());
}

/* Draws what the user asks of a row's item, then writes it. The change is pending until a board that
   has it is drawn, and is taken back when it is refused. The sheet of the item closes with the draw,
   save for sending again, which only shows there how the delivery is doing. */
export function save(of: ItemRef, patch: Patch): void {
  if (!hostReached()) return;
  const { item, missing } = placeOf(of);
  if (missing || !item) {
    showGone(of, missing ?? "item");
    return;
  }
  const key = keyOf(of);
  if (RowStore.pending.value[key]) return;
  const endsEditing = "answer" in patch || "close" in patch;
  const wasEditing = !!RowStore.editing.value[key];
  const draft = RowStore.drafts.value[key];
  const closed = "sendAgain" in patch ? null : openedOf(of);
  const typed = "answer" in patch && patch.answer === draft?.trim();
  const focus = typed ? "ans-" + of.id : document.activeElement?.id;
  const change = { patch, at: new Date().toISOString() };
  const draw = () => {
    put(RowStore.pending, key, { ...change, answeredAt: null });
    if (endsEditing) drop(RowStore.editing, key);
    drawItem(of);
  };
  keepPlace(() => (closed ? closeOpenedRowWith(draw) : draw()));

  function written(): void {
    put(RowStore.pending, key, {
      ...change,
      answeredAt: BoardStore.reads.value,
    });
    setNote("");
    /* The user may have opened the form again meanwhile, and goes on from the draft there. */
    const formOpen = !!RowStore.editing.value[key];
    if (
      "answer" in patch &&
      !formOpen &&
      RowStore.drafts.value[key] === draft
    ) {
      drop(RowStore.drafts, key);
      drawRowValues();
    }
    void readWritten();
  }

  function refused(error: unknown): void {
    keepPlace(() => {
      drop(RowStore.pending, key);
      if (endsEditing && wasEditing) put(RowStore.editing, key, true);
      if (itemAt(of)) drawItem(of);
      else {
        /* The item left the board: what is typed for it is not taken away at once. */
        readItems();
        requestRedraw();
      }
      const refusal = error instanceof Refused ? error : null;
      const gone =
        refusal?.status === 404 ? "session or item" : placeOf(of).missing;
      if (closed && !OpenedStore.opened.value && !(gone && !isTyped(of)))
        openRow(
          { sid: of.sid, kind: "item", key },
          { by: "notice", focus, last: closed },
        );
      if (gone) showGone(of, gone);
      else
        showUnsaved(
          of,
          (refusal?.status === 409 && refusal.sentence) || NOT_SAVED,
        );
    });
  }

  send("sessions/" + of.sid + "/items/" + item.id + "/user", patch).then(
    written,
    refused,
  );
}

/* The draft is kept until the answer is saved, so a refused one is there to be sent again or
   copied. */
export function saveAnswer(of: ItemRef, answer: string): void {
  save(of, { answer });
}

/* Ticks an action as done, or takes the tick back. */
export function tickAction(of: ItemRef, done: boolean): void {
  save(of, ItemRules.tick(itemAt(of), done));
}

/* Closes a decision without an answer, or a report as read. */
export function closeDecision(of: ItemRef): void {
  save(of, { close: true });
}

/* Has the field for the answer, or for the reply to a report, take the place of what was given. What
   is typed there is kept when the field is left. */
export function changeAnswer(of: ItemRef): void {
  put(RowStore.editing, keyOf(of), true);
  redraw();
  answerForm(of)?.querySelector("input")?.focus();
}

export function leaveReply(of: ItemRef): void {
  drop(RowStore.editing, keyOf(of));
  redraw();
}

/* `what` the board no longer has. The sheet of the item stays only for what is typed there, and that
   is lost once it is closed. */
function showGone(of: ItemRef, what: string): void {
  if (openedOf(of) && !isTyped(of)) closeOpenedRow();
  const typing = isAnswering(of) && isTyped(of);
  const text =
    "Not saved: this " +
    what +
    " is no longer on the board." +
    (typing ? " Copy your text before you leave this field." : "");
  showUnsaved(of, text);
  if (typing) RowStore.copyAdvice.value = { of, text };
}

/* The item as its sheet shows it; null while it has none. */
function openedOf(of: ItemRef): OpenedItem | null {
  const key = keyOf(of);
  const drawn = DrawingStore.lists.value?.opened;
  return drawn?.kind === "item" &&
    drawn.key === key &&
    OpenedStore.opened.value?.key === key
    ? drawn
    : null;
}

function answerForm(of: ItemRef): HTMLElement | null {
  const form = document.getElementById("answer-" + of.id);
  return openedOf(of) && isInOpenedRow(form) ? form : null;
}

/* Whether the focus is in the item's answer field, or on the button that saves it. */
function isAnswering(of: ItemRef): boolean {
  return !!openedOf(of) && isInAnswerForm(document.activeElement);
}

function isTyped(of: ItemRef): boolean {
  return !!RowStore.drafts.value[keyOf(of)]?.trim();
}

/* Takes the advice to copy an answer away once its field is left, or gone with its session. */
export function dropCopyAdvice(): void {
  const advice = RowStore.copyAdvice.value;
  if (!advice || isAnswering(advice.of)) return;
  RowStore.copyAdvice.value = null;
  keepPlace(() =>
    drawTogether(() => {
      drop(RowStore.unsaved, keyOf(advice.of));
      if (BoardStore.note.value === advice.text) setNote("");
      drawRowValues();
    }),
  );
}

/* Says why a change was not saved, also in the row and the sheet of the item, since the note may be
   out of sight. A row that is not on screen says it once it is. */
function showUnsaved(of: ItemRef, text: string): void {
  const key = rowKeyOf(of);
  const mark = drawnMark(key) ?? openedOf(of)?.entry.mark ?? markOf(of);
  keepPlace(() =>
    drawTogether(() => {
      setNote(text);
      if (mark !== null) put(RowStore.unsaved, key, { text, mark });
      drawRowValues();
    }),
  );
  /* The words at the foot of the sheet take their room from what scrolls above them. */
  if (openedOf(of)) showAnswerField();
}

function drawnMark(key: string): string | null {
  const lists = DrawingStore.lists.value;
  const row =
    lists && rowsOf(outlineOf(lists)).find((shown) => shown.key === key);
  return row ? row.mark : null;
}

/* ---------- the notice of a start ---------- */

/* It goes at once, and stays away from boards read before the server knew. */
export function dismissWindowNotice(sid: string): void {
  if (!hostReached()) return;
  put(RowStore.noticesDismissed, sid, true);
  redraw();
  send("sessions/" + sid + "/window-notice", { dismissed: true }).then(
    () => {
      setNote("");
      void readWritten(() => drop(RowStore.noticesDismissed, sid));
    },
    () => {
      keepPlace(() => {
        drop(RowStore.noticesDismissed, sid);
        setNote(NOT_SAVED);
        requestRedraw();
      });
    },
  );
}

/* ---------- the tag ---------- */

/* Shows the tag at once, then writes it. While a write for the session is under way the tag only
   waits for it, so that the last one chosen is the last one written. */
export function setTag(sid: string, tag: SessionTag | null): void {
  const session = sessionOf(sid);
  if (!session || !hostReached()) return;
  const failedBefore = SelectionStore.tagFailed.value !== null;
  SelectionStore.tagFailed.value = null;
  if (tag === tagShown(session)) {
    if (failedBefore) redraw();
    return;
  }
  const underWay = RowStore.pendingTags.value[sid]?.answeredAt === null;
  put(RowStore.pendingTags, sid, { tag, answeredAt: null });
  redraw();
  if (!underWay) void writeTag(sid);
}

async function writeTag(sid: string): Promise<void> {
  const chosen = RowStore.pendingTags.value[sid];
  if (!chosen) return;
  const { tag } = chosen;
  const saved = await send("sessions/" + sid + "/tag", { tag }).then(
    () => true,
    () => false,
  );
  const last = RowStore.pendingTags.value[sid] ?? chosen;
  if (last !== chosen && !(saved && last.tag === tag)) return writeTag(sid);
  if (saved)
    put(RowStore.pendingTags, sid, {
      tag,
      answeredAt: BoardStore.reads.value,
    });
  else
    keepPlace(() => {
      drop(RowStore.pendingTags, sid);
      SelectionStore.tagFailed.value = sid;
      requestRedraw();
    });
  /* After a failure as well: a tag written just before it is not on the page yet. */
  await readWritten();
}

/* ---------- archiving ---------- */

/* The menu asks one question at a time. */
export function askToArchive(sid: string): void {
  if (!hostReached()) return;
  confirmEnd(null);
  SelectionStore.confirmArchive.value = sid;
  SelectionStore.archiveFailed.value = null;
  redraw();
}

export function keepSession(): void {
  SelectionStore.confirmArchive.value = null;
  SelectionStore.archiveFailed.value = null;
  redraw();
}

export function archive(sid: string): Promise<void> {
  if (!hostReached()) return Promise.resolve();
  /* Gone from the menu until this try fails as well, so that it is announced again. */
  if (SelectionStore.archiveFailed.value) {
    SelectionStore.archiveFailed.value = null;
    redraw();
  }
  return send("sessions/" + sid + "/archived", { archived: true }).then(
    async () => {
      await readWritten();
      selectNone();
      chooseSession();
      /* The address may still name the archived session, which then stays on screen. */
      if (SelectionStore.sid.value === sid) closeSessionMenu();
      requestRedraw();
    },
    () => {
      SelectionStore.archiveFailed.value = sid;
      requestRedraw();
    },
  );
}
