/* The message box that sends through the server, with what the user has to know before sending and
   what became of the messages sent. */

import { openControlOf } from "../control-opening.ts";
import { isBlank, sendDraft } from "../message-delivery.ts";
import { fitMessageField } from "../message-field.ts";
import type { GrowingBounds } from "../message-field.ts";
import * as MirroredItems from "../rules/mirrored-items.ts";
import { isEnded } from "../rules/notification-rules.ts";
import { isForTerminal } from "../rules/sent-messages.ts";
import { forgetDelivered } from "../sent-messages.ts";
import type { ListedSession } from "../sessions.ts";
import * as BoardStore from "../stores/board.ts";
import * as MessageStore from "../stores/messages.ts";
import { MessageBox } from "./message-box.tsx";
import type { MessageBoxProps, MessageSender } from "./message-box.tsx";
import { OpenControl, SentMessages } from "./sent-messages.tsx";

export function DeliveryBox({
  session,
  bounds,
  elements,
  placeholder,
  isClosed = false,
}: {
  session: ListedSession;
  /** How far the field may grow where the box stands. */
  bounds: () => GrowingBounds;
  /** Holds the elements of the message box while it is on the page. */
  elements?: MessageBoxProps["elements"];
  placeholder?: string;
  /** Unseen and out of reach, while a screen reader still tells what becomes of the messages. */
  isClosed?: boolean;
}) {
  const sid = session.id;
  const takesMessages = session.takesMessages === true;
  const forTerminal = isForTerminal(MessageStore.draftOf(sid).value);
  const dialogOpen = MirroredItems.open(session, isEnded(session)).length > 0;
  const sender: MessageSender = {
    send: () => sendDraft(sid),
    nothingToSend: isBlank,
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
            grow={(grown) => fitMessageField(grown, bounds())}
            elements={elements}
            takesImages={!!BoardStore.images.value && session.images === true}
            ending={session.ending?.state === "ending"}
            sends={!forTerminal}
            placeholder={placeholder}
            inert={isClosed}
          />
          <div class="delivery-notes" aria-live="polite" inert={isClosed}>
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
      <SentMessages session={session} isClosed={isClosed} />
    </div>
  );
}
