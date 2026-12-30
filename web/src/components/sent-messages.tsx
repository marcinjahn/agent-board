/* What became of the messages sent to a session through the server, the newest first. */

import { openControlOf } from "../control-opening.ts";
import { sendAgain } from "../message-delivery.ts";
import * as SentRules from "../rules/sent-messages.ts";
import type { SentMessage } from "../rules/sent-messages.ts";
import { discardSent } from "../sent-messages.ts";
import * as MessageStore from "../stores/messages.ts";
import { useCopy } from "./copy-state.ts";

/* Stands on the page without messages too: a screen reader says only what comes into a region it
   knows already. */
export function SentMessages({ sid }: { sid: string }) {
  const messages = MessageStore.sent.value[sid] ?? [];
  return (
    <div class="sent-messages" aria-live="polite">
      {messages.length > 0 && (
        <ul aria-label="Messages sent">
          {messages.map((message) => (
            <SentLine key={message.key} sid={sid} message={message} />
          ))}
        </ul>
      )}
    </div>
  );
}

function SentLine({ sid, message }: { sid: string; message: SentMessage }) {
  const { tone, text } = SentRules.words(message);
  return (
    <li class="sent-message" data-state={message.state}>
      <span class="sent-message-text">{SentRules.startOf(message.text)}</span>
      <span class={tone ? "hint " + tone : "hint"}>{text}</span>
      {SentRules.isLeftToUser(message) && (
        <span class="sent-message-actions">
          <button
            type="button"
            class="btn quiet"
            onClick={() => sendAgain(sid, message.key)}
          >
            Send again
          </button>
          <CopyMessage text={message.text} />
          <button
            type="button"
            class="btn quiet"
            onClick={() => discardSent(sid, message.key)}
          >
            Discard
          </button>
          {message.state === "unconfirmed" && <OpenControl sid={sid} />}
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
