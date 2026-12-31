/* Says which block of a sheet a press is unfolding, so that the style sheet can have what comes into
   it arrive. To be called at the press, before the block is drawn anew. */
export function markUnfolding(button: HTMLElement): void {
  if (button.getAttribute("aria-expanded") === "true") return;
  const block = button.closest<HTMLElement>("li, section");
  if (!block) return;
  block.dataset.unfolding = "";
  /* What arrives may be drawn later than the press, so its own end is waited for. */
  block.addEventListener("animationend", () => delete block.dataset.unfolding, {
    once: true,
  });
}
