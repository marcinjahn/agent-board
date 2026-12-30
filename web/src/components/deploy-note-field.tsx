/* The field for what the user tells the hub about a deploy. A text over the limit stays as typed, and
   whoever draws the field does not send it, see `noteFits()`. */

import { noteCount, noteFits } from "../rules/deploys.ts";

export function DeployNoteField({
  id,
  label,
  value,
  disabled,
  onInput,
}: {
  /** Unique on the page. */
  id: string;
  label: string;
  value: string;
  disabled?: boolean;
  onInput: (text: string) => void;
}) {
  const count = noteCount(value);
  const fits = noteFits(value);
  return (
    <div class="deploy-note">
      <label for={id}>{label}</label>
      <textarea
        id={id}
        class="field"
        rows={3}
        placeholder="stop before the production deploy and wait for my signal"
        value={value}
        disabled={disabled}
        aria-invalid={fits ? undefined : "true"}
        aria-describedby={count ? id + "-count" : undefined}
        onInput={(event) => onInput(event.currentTarget.value)}
      />
      {count && (
        <span id={id + "-count"} class={"hint" + (fits ? "" : " bad")}>
          {count}
        </span>
      )}
    </div>
  );
}
