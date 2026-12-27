/* What the user changes on the board: the items of the rows, the session archived and the
   notice of its start dismissed. */

import { refresh } from "./board-reading.ts";
import { outlineOf } from "./decisions-lists.ts";
import { rowElement } from "./components/tracked-row.ts";
import { itemAt, keyOf, placeOf, rowKeyOf } from "./item-place.ts";
import type { ItemRef } from "./item-place.ts";
import { showNeedsYouCount } from "./needs-you.ts";
import { drawRowValues, drawTogether, setNote } from "./page.tsx";
import { keepPlace } from "./place.ts";
import { redraw, redrawItem, requestRedraw } from "./redraw.ts";
import { rowsOf } from "./rules/list-outline.ts";
import * as NotificationRules from "./rules/notification-rules.ts";
import type { Patch } from "./rules/pending-change.ts";
import { chooseSession, readItems } from "./selected-session.ts";
import { postJson } from "./server.ts";
import { needsYouCount } from "./sessions.ts";
import * as BoardStore from "./stores/board.ts";
import * as DrawingStore from "./stores/drawing.ts";
import { drop, put } from "./stores/keyed.ts";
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
  if (!BoardStore.offline.value) showNeedsYouCount(needsYouCount());
}

/* Draws what the user asks of a row's item, then writes it. The change is pending until a board that
   has it is drawn, and is taken back when it is refused. */
export function save(of: ItemRef, patch: Patch): void {
  /* Where the row says why it was not: beside the button pressed, or at the answer field. */
  const beside = "close" in patch || "sendAgain" in patch;
  const { item, missing } = placeOf(of);
  if (missing || !item) {
    showGone(of, missing ?? "item", beside);
    return;
  }
  const key = keyOf(of);
  if (RowStore.pending.value[key]) {
    /* The browser has ticked the box already; this puts it back. */
    drawRowValues();
    return;
  }
  const endsEditing = "answer" in patch || "close" in patch;
  const wasEditing = !!RowStore.editing.value[key];
  const hadFocus = !!answerForm(of)?.contains(document.activeElement);
  const draft = RowStore.drafts.value[key];
  const change = { patch, at: new Date().toISOString() };
  keepPlace(() => {
    put(RowStore.pending, key, { ...change, answeredAt: null });
    /* An item that is answered is shown open. */
    drop(RowStore.folded, key);
    if (endsEditing) drop(RowStore.editing, key);
    drawItem(of);
  });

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
        /* The item left the board: what is typed in its row is not taken away at once. */
        readItems();
        requestRedraw();
      }
      if (hadFocus && document.activeElement === rowElement(key))
        answerForm(of)?.querySelector("input")?.focus({ preventScroll: true });
      const refusal = error instanceof Refused ? error : null;
      if (refusal?.status === 404) showGone(of, "session or item", beside);
      else
        showUnsaved(
          of,
          (refusal?.status === 409 && refusal.sentence) || NOT_SAVED,
          beside,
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

/* Closes a decision without an answer, or a report as read. */
export function closeDecision(of: ItemRef): void {
  save(of, { close: true });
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
  if (!advice || answerForm(advice.of)?.contains(document.activeElement))
    return;
  RowStore.copyAdvice.value = null;
  keepPlace(() =>
    drawTogether(() => {
      drop(RowStore.unsaved, keyOf(advice.of));
      if (BoardStore.note.value === advice.text) setNote("");
      drawRowValues();
    }),
  );
}

/* Says why a change was not saved, also in the row where it has a line for it, since the note may be
   out of sight. The browser ticks a checkbox before anything is written; the draw puts it back to
   what the row was drawn from. */
function showUnsaved(of: ItemRef, text: string, beside: boolean): void {
  const key = rowKeyOf(of);
  const lists = DrawingStore.lists.value;
  const row =
    lists && rowsOf(outlineOf(lists)).find((shown) => shown.key === key);
  keepPlace(() =>
    drawTogether(() => {
      setNote(text);
      if (row) put(RowStore.unsaved, key, { text, beside, mark: row.mark });
      drawRowValues();
    }),
  );
}

/* ---------- the notice of a start ---------- */

/* It goes at once, and stays away from boards read before the server knew. */
export function dismissWindowNotice(sid: string): void {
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
  send("sessions/" + sid + "/archived", { archived: true }).then(
    async () => {
      await readWritten();
      SelectionStore.sid.value = null;
      chooseSession();
      requestRedraw();
    },
    () => setNote("Could not archive this session. Try again."),
  );
}
