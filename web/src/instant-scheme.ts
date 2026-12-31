/* A change of the colour scheme shows at once. The controls ease their colours when they answer the
   pointer, and would ease them into another scheme as well. */

function finishColourTransitions(): void {
  /* Reading them brings the style up to date, so those that the change starts are among them. */
  for (const animation of document.getAnimations())
    if (
      animation instanceof CSSTransition &&
      /color|shadow/.test(animation.transitionProperty)
    )
      animation.finish();
}

/* The system changes the scheme, and data-theme names one that the page holds instead. */
export function switchSchemeAtOnce(): void {
  matchMedia("(prefers-color-scheme: dark)").addEventListener(
    "change",
    finishColourTransitions,
  );
  new MutationObserver(finishColourTransitions).observe(
    document.documentElement,
    { attributeFilter: ["data-theme"] },
  );
}
