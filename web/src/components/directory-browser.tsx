/* The start form's directory browser: it lists what the server says is in a directory and hands the
   one it ends on back to the form. */

import { Fragment } from "preact";
import { useLayoutEffect, useRef } from "preact/hooks";

import { barStands } from "../frame.ts";
import { closeBrowser, listDirectory } from "../start-form.ts";
import type { DirectoryBrowser as BrowserState, Listing } from "../stores/start-form.ts";
import { Icon, NoticeBox } from "./marks.tsx";

export function DirectoryBrowser({
  state,
  disabled,
  onUse,
}: {
  state: BrowserState;
  disabled: boolean;
  onUse: (path: string) => void;
}) {
  const { open, listing, loading, answers } = state;
  const box = useRef<HTMLFieldSetElement>(null);
  const listed = !!listing;

  /* On a phone the browser stands below the form. */
  useLayoutEffect(() => {
    if (listed && barStands()) box.current?.scrollIntoView({ block: "nearest" });
  }, [listed]);

  return (
    <fieldset
      ref={box}
      class="pane start-browser"
      id="start-browser"
      hidden={!open}
      disabled={disabled}
    >
      {open && loading && <p class="hint">Loading…</p>}
      {/* Every answer makes the content anew, so the focus does not stay on a row that now names
          another directory. */}
      {open && !loading && (
        <Fragment key={answers}>
          <Answer listing={listing} problem={state.problem} onUse={onUse} />
        </Fragment>
      )}
    </fieldset>
  );
}

function Answer({
  listing,
  problem,
  onUse,
}: {
  listing: Listing | null;
  problem: string;
  onUse: (path: string) => void;
}) {
  return (
    <>
      <div class="pane-head">
        {listing && <h3 class="start-path">{listing.path}</h3>}
        <div class="start-actions">
          {listing && (
            <button type="button" class="btn quiet" onClick={() => onUse(listing.path)}>
              Use this directory
            </button>
          )}
          <button type="button" class="btn quiet" onClick={closeBrowser}>
            Close browser
          </button>
        </div>
      </div>
      {!!problem && (
        <NoticeBox tone="bad" role="alert">
          {problem}
        </NoticeBox>
      )}
      {listing && <Entries listing={listing} />}
    </>
  );
}

function Entries({ listing }: { listing: Listing }) {
  const { path, parent, directories } = listing;
  return (
    <>
      {parent !== null && (
        <DirectoryButton
          label=".."
          description={"Up to " + parent}
          onClick={() => listDirectory(parent)}
        />
      )}
      {directories.length > 0 ? (
        <ul class="path-list" aria-label={"Directories in " + path}>
          {directories.map((name) => (
            <li key={name}>
              <DirectoryButton
                label={name}
                onClick={() => listDirectory(path.replace(/\/$/, "") + "/" + name)}
              />
            </li>
          ))}
        </ul>
      ) : (
        <p class="hint">No directories in here.</p>
      )}
    </>
  );
}

/* A directory as a row of a list. */
export function DirectoryButton({
  label,
  description,
  onClick,
}: {
  label: string;
  description?: string;
  onClick: () => void;
}) {
  return (
    <button type="button" class="btn path" aria-label={description} onClick={onClick}>
      <Icon name="folder" />
      <span>{label}</span>
    </button>
  );
}
