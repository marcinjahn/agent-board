/* The page's switch. Whoever draws it gives it its label. */

/* While `busy` a press changes nothing; the switch is not `disabled`, which would take the focus
   from it. */
export function Switch({
  id,
  on,
  busy = false,
  onSwitch,
}: {
  id?: string;
  on: boolean;
  busy?: boolean;
  onSwitch: (on: boolean) => void;
}) {
  /* A browser that knows the `switch` attribute draws the switch; elsewhere the styles do. */
  const drawn = !("switch" in HTMLInputElement.prototype);
  /* Spread, because the attribute is not among those the types know. */
  const asSwitch = { switch: true };
  return (
    <input
      type="checkbox"
      id={id}
      class={drawn ? "switch drawn" : "switch"}
      {...asSwitch}
      checked={on}
      aria-disabled={busy}
      onClick={(event) => {
        if (busy) event.preventDefault();
      }}
      onChange={(event) => onSwitch(event.currentTarget.checked)}
    />
  );
}
