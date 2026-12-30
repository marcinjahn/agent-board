/* A tap beside something that stands open over the page closes it and does nothing else.

   The browser says it is a tap only by what does not come: no movement and no `pointercancel`, which
   is how a scroll begins. A click cannot be waited for, because iOS sends none on plain parts of a
   page, so the pointer going up counts, and what the browser makes of the tap afterwards is kept
   from the page. */

/* How far a finger may slip in a tap, in CSS pixels. */
const SLIP = 10;

/* `opened` gives the element that stands open, or null while there is none. */
export function followOutsideTaps(
  opened: () => Element | null,
  close: () => void,
): void {
  let down: { id: number; x: number; y: number } | null = null;
  let swallows = false;

  const isOutside = ({ target }: Event): boolean => {
    const element = opened();
    return !!element && !(target instanceof Node && element.contains(target));
  };
  const hasSlipped = ({ clientX, clientY }: PointerEvent): boolean =>
    !!down && Math.hypot(clientX - down.x, clientY - down.y) > SLIP;

  const swallow = (event: Event): void => {
    if (!swallows) return;
    event.preventDefault();
    event.stopPropagation();
  };

  const capture = { capture: true };
  document.addEventListener(
    "pointerdown",
    (event) => {
      swallows = false;
      down =
        event.isPrimary && event.button === 0 && isOutside(event)
          ? { id: event.pointerId, x: event.clientX, y: event.clientY }
          : null;
    },
    capture,
  );
  document.addEventListener(
    "pointermove",
    (event) => {
      if (event.pointerId === down?.id && hasSlipped(event)) down = null;
    },
    capture,
  );
  document.addEventListener("pointercancel", () => (down = null), capture);
  document.addEventListener(
    "pointerup",
    (event) => {
      const isTap = event.pointerId === down?.id && !hasSlipped(event);
      down = null;
      if (!isTap || !isOutside(event)) return;
      swallows = true;
      close();
    },
    capture,
  );
  /* Of a finger all of these come after the pointer went up, and a prevented `touchend` keeps the
     others from coming. */
  document.addEventListener("touchend", swallow, {
    capture: true,
    passive: false,
  });
  /* With a mouse the button goes down first, which would give the focus to a field under it. */
  document.addEventListener(
    "mousedown",
    (event) => {
      if (down) event.preventDefault();
      swallow(event);
    },
    capture,
  );
  document.addEventListener("mouseup", swallow, capture);
  document.addEventListener(
    "click",
    (event) => {
      /* A key's click has no detail. */
      if (event.detail === 0) return;
      swallow(event);
      swallows = false;
    },
    capture,
  );
}
