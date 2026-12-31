import { defineConfig } from "@playwright/test";

import { suiteFont } from "./tests/browser/support/suite-font";

export default defineConfig({
  testDir: "tests/browser",
  globalSetup: suiteFont() && "./tests/browser/support/font-setup.ts",
  outputDir: "test-results",
  reporter: "list",
  workers: 4,
  retries: 0,
  forbidOnly: Boolean(process.env.CI),
  use: {
    browserName: "chromium",
    screenshot: "off",
    trace: "off",
    video: "off",
    /* Nothing moves unless a case asks for motion. */
    contextOptions: { reducedMotion: "reduce" },
  },
  projects: [
    {
      name: "desk",
      use: { viewport: { width: 1400, height: 900 } },
    },
    {
      name: "phone",
      /* A case tagged `@any-size` runs at the desk alone. The tag promises that neither its steps
         nor its assertions need layout, size, touch or the state of the keyboard, and that the code
         it covers has no branch on them. */
      grepInvert: /@any-size/,
      use: {
        viewport: { width: 390, height: 844 },
        deviceScaleFactor: 2,
        hasTouch: true,
        isMobile: true,
      },
    },
  ],
});
