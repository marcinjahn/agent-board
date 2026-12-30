/* What became of the messages sent to a session through the server, the newest first. */

import { openControlOf } from "../control-opening.ts";
import { sendAgain } from "../message-delivery.ts";
import * as SentRules from "../rules/sent-messages.ts";
import type { SentMessage } from "../rules/sent-messages.ts";
import { discardSent, sentTo, undeliveredTo } from "../sent-messages.ts";
import { controlState } from "../sessions.ts";
import type { ListedSession } from "../sessions.ts";
import { useCopy } from "./copy-state.ts";
import { hostHeld } from "./host-held.ts";

/* Stands on the page without messages too: a screen reader says only what comes into a region it
   knows already. A delivered message goes with the typing of the next, so without a box it is not
   shown at all. */
export function SentMessages({
  session,
  isClosed = false,
}: {
  session: ListedSession;
  /** In a box that is closed: read out as before, with nothing to press. */
  isClosed?: boolean;
}) {
  const sid = session.id;
  const takesMessages = session.takesMessages === true;
  const messages = takesMessages ? sentTo(sid) : undeliveredTo(sid);
  const hasControl = controlState(session) === "live";
  return (
    <div class="sent-messages" aria-live="polite">
      {messages.length > 0 && (
        <ul aria-label="Messages sent">
          {messages.map((message) => (
            <SentLine
              key={message.key}
              sid={sid}
              message={message}
              takesMessages={takesMessages}
              hasControl={hasControl}
              isClosed={isClosed}
            />
          ))}
        </ul>
      )}
    </div>
  );
}

function SentLine({
  sid,
  message,
  takesMessages,
  hasControl,
  isClosed,
}: {
  sid: string;
  message: SentMessage;
  takesMessages: boolean;
  hasControl: boolean;
  isClosed: boolean;
}) {
  const { tone, text } = SentRules.words(message);
  return (
    <li class="sent-message" data-state={message.state}>
      <span class="sent-message-text">{SentRules.startOf(message.text)}</span>
      <span class={tone ? "hint " + tone : "hint"}>{text}</span>
      {SentRules.isLeftToUser(message) && (
        <span class="sent-message-actions" inert={isClosed}>
          {takesMessages && (
            <button
              type="button"
              class="btn quiet"
              onClick={() => sendAgain(sid, message.key)}
              {...hostHeld()}
            >
              Send again
            </button>
          )}
          <CopyMessage text={message.text} />
          <button
            type="button"
            class="btn quiet"
            onClick={() => discardSent(sid, message.key)}
          >
            Discard
          </button>
          {message.state === "unconfirmed" && hasControl && (
            <OpenControl sid={sid} />
          )}
        </span>
      )}
    </li>
  );
}

function CopyMessage({ text }: { text: string }) {
  const [said, copy] = useCopy(text);
  return (
    <>
      <button type="button" class="btn quiet" onClick={copy}>
        {said === "copied" ? "Copied" : "Copy"}
      </button>
      {said === "failed" && <span class="hint bad">Could not be copied.</span>}
    </>
  );
}

export function OpenControl({ sid }: { sid: string }) {
  return (
    <button type="button" class="btn quiet" onClick={() => openControlOf(sid)}>
      Open Control
    </button>
  );
}
