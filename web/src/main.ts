/* The page's entry: it mounts the page, sets its listeners and draws it for the first time. */

import { readAddresses } from "./addresses.ts";
import "@xterm/xterm/css/xterm.css";
import "./styles/tokens.css";
import "./styles/base.css";
import "./styles/layout.css";
import "./styles/components.css";

import { applyAppearance } from "./appearance.ts";
import {
  followAddress,
  openTappedNotice,
  poll,
  startPolling,
} from "./board-reading.ts";
import { rescaleTerminalSoon } from "./control-view.ts";
import { followCursor } from "./cursor.ts";
import { readStoredFolds } from "./folds.ts";
import { followHiding } from "./hidden-scheme.ts";
import {
  finePointer,
  followStoredWidth,
  readClosedPanes,
  readStoredWidths,
  updateLayout,
} from "./layout.ts";
import { switchSchemeAtOnce } from "./instant-scheme.ts";
import { closeMessageBox, openedBox } from "./message-opening.ts";
import { followKeyboard } from "./on-screen-keyboard.ts";
import { followOutsideTaps } from "./outside-tap.ts";
import { followKeys } from "./page-keys.ts";
import { followReader } from "./notices.ts";
import { followPageBuild } from "./page-build.ts";
import { openHistory, takePairingCode } from "./page-history.ts";
import { mountPage } from "./page.tsx";
import { openPairing } from "./pairing-screen.ts";
import { followTime } from "./passing-time.ts";
import { followNotifications, openPush } from "./push.ts";
import { followHolds, redraw, requestRedraw } from "./redraw.ts";
import "./registered-views.ts";
import { followResources } from "./resource-reading.ts";
import { followMenu, followPane } from "./sheet-place.ts";
import { followSight } from "./step-work.ts";
import * as BoardStore from "./stores/board.ts";
import * as NotificationStore from "./stores/notifications.ts";
import * as Remembered from "./stores/remembered.ts";
import {
  drawTerminalAnew,
  tellPageFocused,
  tellPageVisible,
  wakeTerminal,
} from "./terminal.ts";
import { followColours } from "./terminal-look.ts";
import { followTerminalPointer } from "./terminal-pointer.ts";

/* First, because all that follows looks for the page's elements. */
mountPage();

/* iOS Safari applies `:active` to a touched element only when a touch listener is present. */
document.addEventListener("touchstart", () => {}, { passive: true });

followKeyboard();
followPane();
followMenu();
followKeys();
followOutsideTaps(openedBox, () => closeMessageBox("nowhere"));
followNotifications(openTappedNotice);

window.addEventListener("storage", function (e) {
  followStoredWidth(e.key);
  if (
    e.key === Remembered.TERMINAL_KEY ||
    e.key === Remembered.SESSIONS_PANE_KEY ||
    e.key === null
  ) {
    readClosedPanes();
    requestRedraw();
  }
});

/* Taken before the address is read for a session. */
const pairingCode = takePairingCode();

followHolds();
followCursor();
followAddress();
followReader();
followTime();
followSight();
followTerminalPointer();

window.addEventListener("resize", updateLayout);
finePointer.addEventListener("change", updateLayout);
applyAppearance();
switchSchemeAtOnce();
followColours();
followHiding();
if (document.fonts) {
  document.fonts.ready.then(updateLayout);
  document.fonts.addEventListener("loadingdone", updateLayout);
}
window.addEventListener("resize", rescaleTerminalSoon);
if (window.visualViewport)
  window.visualViewport.addEventListener("resize", rescaleTerminalSoon);
if (document.fonts) {
  document.fonts.ready.then(rescaleTerminalSoon);
  document.fonts.addEventListener("loadingdone", drawTerminalAnew);
}
window.addEventListener("online", wakeTerminal);

readStoredWidths();
readClosedPanes();
readStoredFolds();
redraw();
updateLayout();
/* Once the arrangement is known, and before the board chooses a session by the address. */
openHistory();
if (pairingCode !== null) openPairing(pairingCode);
NotificationStore.readSwitchFacts();
openPush();
followPageBuild();
startPolling();
readAddresses();
followResources();

window.addEventListener("focus", function () {
  tellPageFocused(true);
});
window.addEventListener("blur", function () {
  tellPageFocused(false);
});
window.addEventListener("pagehide", function () {
  tellPageVisible(false);
});
document.addEventListener("visibilitychange", function () {
  tellPageVisible(!document.hidden);
  wakeTerminal();
  if (document.hidden) return;
  if (BoardStore.phase.value === "ready") requestRedraw();
  NotificationStore.readSwitchFacts();
  openPush();
  poll();
});
