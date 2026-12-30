import type { Page } from "@playwright/test";

/** Keeps what the page copies inside the page, away from the machine's clipboard. */
export async function standInForClipboard(
  page: Page,
): Promise<() => Promise<string[]>> {
  await page.addInitScript(() => {
    const copied: string[] = [];
    Object.assign(window, { copied });
    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: {
        writeText: async (text: string) => {
          copied.push(text);
        },
      },
    });
  });
  return () =>
    page.evaluate(() => (window as unknown as { copied: string[] }).copied);
}

/**
 * Has the page reach no clipboard API, as over plain HTTP, and puts a made-up copy command in the
 * place of the browser's, which is never called: it keeps the text selected in the field that the
 * page copies from. `refuse()` says whether the command is refused from then on.
 */
export async function standInForCopyCommand(page: Page): Promise<{
  copied: () => Promise<string[]>;
  refuse: (refused: boolean) => Promise<void>;
}> {
  await page.addInitScript(() => {
    const state = { copied: [] as string[], refused: false };
    Object.assign(window, { copyCommand: state });
    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: undefined,
    });
    document.execCommand = (command) => {
      const field = document.activeElement;
      if (
        state.refused ||
        command !== "copy" ||
        !(field instanceof HTMLTextAreaElement) ||
        !field.matches(".clipboard-buffer")
      )
        return false;
      state.copied.push(
        field.value.slice(field.selectionStart, field.selectionEnd),
      );
      return true;
    };
  });
  type Stand = { copyCommand: { copied: string[]; refused: boolean } };
  return {
    copied: () =>
      page.evaluate(() => (window as unknown as Stand).copyCommand.copied),
    refuse: (refused) =>
      page.evaluate((refused) => {
        (window as unknown as Stand).copyCommand.refused = refused;
      }, refused),
  };
}
