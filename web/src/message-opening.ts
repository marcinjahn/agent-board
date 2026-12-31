/* The message button of the phone and the box it opens in the row's place: what the button leads to,
   and how the box opens and closes. */

import { controlMessageBox } from "./components/control-view.tsx";
import type { ControlSnapshot } from "./components/control-view.tsx";
import {
  focusMessageButton,
  messageButtonStands,
} from "./components/message-button.tsx";
import { focusOpenedBox, overviewFoot } from "./components/overview-foot.tsx";
import type { PageSnapshot } from "./components/page.tsx";
import { isBlank } from "./message-delivery.ts";
import type { OverviewMessage } from "./overview-message.ts";
import { drawMessageBox } from "./page.tsx";
import { messageButton } from "./rules/message-button.ts";
import type {
  MessageButtonLook,
  MessageTarget,
} from "./rules/message-button.ts";
import { undeliveredTo } from "./sent-messages.ts";
import * as DeploysStore from "./stores/deploys.ts";
import * as LayoutStore from "./stores/layout.ts";
import * as MessageStore from "./stores/messages.ts";
import * as OpenedStore from "./stores/opened.ts";
import * as SelectionStore from "./stores/selection.ts";
import * as ControlsStore from "./stores/session-controls.ts";
import * as StartFormStore from "./stores/start-form.ts";

type Shown = Pick<PageSnapshot, "shown" | "message">;

export function messageTarget(
  { shown, message }: Shown,
  control: ControlSnapshot,
): MessageTarget {
  if (shown.control) return { where: "control", field: controlField(control) };
  return message ? overviewTarget(message) : { where: "nowhere" };
}

function controlField({ shown, live, messageBox, ending }: ControlSnapshot) {
  if (!shown || !live || !messageBox) return "absent";
  return ending ? "disabled" : "there";
}

function overviewTarget(message: OverviewMessage): MessageTarget {
  const where = "overview";
  if (message.form === "line")
    return { where, form: "line", text: message.text };
  if (message.form === "none") return { where, form: "none" };
  return {
    where,
    form: "box",
    ending: message.session.ending?.state === "ending",
  };
}

/* Read while a component draws, it draws that component again with the draft and what becomes of the
   messages sent. */
export function messageLook(
  sid: string,
  target: MessageTarget,
): MessageButtonLook {
  return messageButton({
    target,
    hasDraft: !isBlank(MessageStore.draftOf(sid).value),
    undelivered: undeliveredTo(sid),
  });
}

/* Closes the box where what is about to be drawn has no place for it. */
export function closeUnfitBox(
  snapshot: PageSnapshot | null,
  control: ControlSnapshot,
): void {
  const open = MessageStore.openBox.value;
  if (!open) return;
  const fits =
    snapshot?.arrangement === "phone" &&
    !!snapshot.message &&
    snapshot.message.session.id === open.sid &&
    isAt(open) &&
    messageLook(open.sid, messageTarget(snapshot, control)).press === "open" &&
    !sheetOpen();
  if (!fits) MessageStore.openBox.value = null;
}

type Spot = NonNullable<typeof MessageStore.openBox.value>;

function isAt({ sid, place }: Spot): boolean {
  return (
    SelectionStore.sid.value === sid && SelectionStore.place.value === place
  );
}

function sheetOpen(): boolean {
  return (
    LayoutStore.menuOpen.value ||
    LayoutStore.settingsOpen.value ||
    LayoutStore.usageOpen.value ||
    LayoutStore.shortcutsOpen.value ||
    OpenedStore.opened.value !== null ||
    DeploysStore.opened.value !== null ||
    DeploysStore.asking.value !== null ||
    ControlsStore.resumeSheet.value !== null ||
    StartFormStore.start.value.form === "shown"
  );
}

/* Where the focus goes back to the message button once the on-screen keyboard has gone, which hides
   the button while it is open. */
let owedFocus: Spot | null = null;

/* All in the task of the press: a phone opens its keyboard for a focus given there only. */
export function pressMessageButton(
  sid: string,
  press: MessageButtonLook["press"],
): void {
  if (press === "none") return;
  owedFocus = null;
  if (press === "focus") {
    controlMessageBox()?.field.focus();
    return;
  }
  MessageStore.openBox.value = { sid, place: SelectionStore.place.value };
  drawMessageBox();
  focusOpenedBox();
}

/* `focus`: whether the focus goes on to the message button or nowhere new. */
export function closeMessageBox(focus: "button" | "nowhere"): void {
  const spot = MessageStore.openBox.value;
  if (!spot) return;
  const underKeyboard = LayoutStore.keyboardUse.value !== null;
  const focused = document.activeElement;
  if (focused instanceof HTMLElement && overviewFoot()?.contains(focused))
    focused.blur();
  MessageStore.openBox.value = null;
  drawMessageBox();
  if (focus === "nowhere") return;
  if (underKeyboard) owedFocus = spot;
  else focusMessageButton();
}

/* Called after each reading of the keyboard. What has taken the focus meanwhile keeps it. */
export function giveOwedFocus(): void {
  if (!owedFocus) return;
  const focused = document.activeElement;
  if (
    (focused && focused !== document.body) ||
    !isAt(owedFocus) ||
    MessageStore.openBox.value
  ) {
    owedFocus = null;
    return;
  }
  if (LayoutStore.keyboardUse.value !== null || !messageButtonStands()) return;
  owedFocus = null;
  focusMessageButton();
}

/* The element of the open box, or null while it is closed. */
export function openedBox(): HTMLElement | null {
  return MessageStore.openBox.value && overviewFoot();
}
