/* The sheet in which the user asks for a deploy and may write a note for the hub. It follows the stores
   by itself. */

import { useLayoutEffect, useRef } from "preact/hooks";

import {
  changeRequestNote,
  closeDeployForm,
  formOpener,
  isAsked,
  sendDeploy,
} from "../deploy-form.ts";
import { focusIfSeen } from "../focus.ts";
import { deployRef, noteFits } from "../rules/deploys.ts";
import * as DeploysStore from "../stores/deploys.ts";
import { deployRowId } from "./deploy-entry.tsx";
import { DeployNoteField } from "./deploy-note-field.tsx";
import { hostHeld } from "./host-held.ts";
import { RefusalLine } from "./row-parts.tsx";
import { Sheet } from "./sheet.tsx";
import { rowElement } from "./tracked-row.ts";

const FORM_ID = "deploy-request-form";
const WIDTH = 560;

export function DeployForm() {
  const asking = DeploysStore.asking.value;
  const target = asking?.target;
  const url = target?.url ?? "";
  const text = DeploysStore.requestDrafts.value[url] ?? "";
  const underWay = isAsked(url);
  const form = useRef<HTMLFormElement>(null);
  /* What the open form is about, for when it closes. */
  const about = useRef<string | null>(null);

  useLayoutEffect(() => {
    const left = about.current;
    about.current = asking?.about ?? null;
    if (asking) {
      const field = form.current?.querySelector("textarea");
      field?.focus();
      field?.setSelectionRange(field.value.length, field.value.length);
    } else if (left !== null) {
      const back = { preventScroll: true };
      /* A press in the sheet of an entry is gone with it, and its row is not. */
      if (!focusIfSeen(formOpener(), back))
        focusIfSeen(rowElement(deployRowId(left)), back);
    }
  }, [asking]);

  return (
    <Sheet
      id="deploy-form"
      label={target ? "Deploy " + deployRef(target) : ""}
      open={!!asking}
      clearOfPlaces
      width={WIDTH}
      onClose={closeDeployForm}
      foot={
        asking && (
          <>
            <RefusalLine
              text={DeploysStore.refusals.value[asking.about] ?? null}
            />
            <button
              type="submit"
              form={FORM_ID}
              class="btn primary"
              disabled={underWay || !noteFits(text)}
              {...hostHeld()}
            >
              Deploy
            </button>
            <button type="button" class="btn quiet" onClick={closeDeployForm}>
              Cancel
            </button>
          </>
        )
      }
    >
      {target && (
        <form
          ref={form}
          id={FORM_ID}
          class="deploy-note-form"
          onSubmit={(event) => {
            event.preventDefault();
            void sendDeploy();
          }}
        >
          {target.title && <h3 class="deploy-form-title">{target.title}</h3>}
          <DeployNoteField
            id="deploy-form-note"
            label="Note for the hub (optional)"
            value={text}
            disabled={underWay}
            onInput={changeRequestNote}
          />
        </form>
      )}
    </Sheet>
  );
}
