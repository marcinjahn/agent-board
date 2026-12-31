import { expect, type Locator } from "@playwright/test";

/* What the main part of Pause all can show, the fullest first. */
const FACE_STEPS = ["full", "object", "number", "tight"];

/** Expects the main part of Pause all, `button`, to draw the fullest of its steps that is not wider
    than its room, whatever the font, and gives the words that step shows for `target`. */
export async function expectFittingStep(
  button: Locator,
  target: string,
): Promise<string> {
  const face = button.locator(".pause-all-face");
  await expect
    .poll(
      () =>
        face.evaluate((element, steps) => {
          const room = element.closest("button")!.clientWidth + 0.5;
          const drawn = element.dataset.step!;
          const fits = (step: string) => {
            element.dataset.step = step;
            return element.getBoundingClientRect().width <= room;
          };
          const fuller = steps[steps.indexOf(drawn) - 1];
          const fullerFits = fuller !== undefined && fits(fuller);
          const drawnFits = fits(drawn);
          return { drawnFits, fullerFits };
        }, FACE_STEPS),
      "whether the step of Pause all and the one before it fit",
    )
    .toEqual({ drawnFits: true, fullerFits: false });
  const step = await face.getAttribute("data-step");
  if (step === "full") return `Pause ${target}`;
  return step === "object" ? target : "";
}
