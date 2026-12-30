/* The message box that sends through the server, with what the user has to know before sending and
   what became of the messages sent. */

import { openControlOf } from "../control-opening.ts";
import { sendDraft } from "../message-delivery.ts";
import { fitMessageField } from "../message-field.ts";
import type { GrowingBounds } from "../message-field.ts";
import type { Session } from "../payloads.ts";
import * as MirroredItems from "../rules/mirrored-items.ts";
import { isEnded } from "../rules/notification-rules.ts";
import { isForTerminal } from "../rules/sent-messages.ts";
import { forgetDelivered } from "../sent-messages.ts";
import * as BoardStore from "../stores/board.ts";
import * as MessageStore from "../stores/messages.ts";
import { MessageBox } from "./message-box.tsx";
import type { MessageSender } from "./message-box.tsx";
import { OpenControl, SentMessages } from "./sent-messages.tsx";

export function DeliveryBox({
  session,
  bounds,
}: {
  session: Session;
  /** How far the field may grow where the box stands. */
  bounds: () => GrowingBounds;
}) {
  const sid = session.id;
  const takesMessages = session.takesMessages === true;
  const forTerminal = isForTerminal(MessageStore.draftOf(sid).value);
  const dialogOpen = MirroredItems.open(session, isEnded(session)).length > 0;
  const sender: MessageSender = {
    send: () => sendDraft(sid),
    typed: () => forgetDelivered(sid),
    pictures: { openElsewhere: () => openControlOf(sid) },
  };
  return (
    <div class="delivery-box">
      {takesMessages && (
        <>
          <MessageBox
            place="overview"
            sid={sid}
            sender={sender}
            grow={(elements) => fitMessageField(elements, bounds())}
            takesImages={!!BoardStore.images.value && session.images === true}
            ending={session.ending?.state === "ending"}
            sends={!forTerminal}
          />
          <div class="delivery-notes" aria-live="polite">
            {dialogOpen && (
              <p class="hint">
                A dialog is open in this session. A message would answer it.
              </p>
            )}
            {forTerminal && (
              <p class="hint">
                Input that begins with / or ! goes to the terminal.{" "}
                <OpenControl sid={sid} />
              </p>
            )}
          </div>
        </>
      )}
      <SentMessages sid={sid} />
    </div>
  );
}
