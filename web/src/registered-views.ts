/* Registers every view module of `views/`, so that a new one needs no line of its own. */

import extraViews from "virtual:extra-views";

import { register } from "./views.ts";
import type { ViewModule } from "./views.ts";

/* A file that both patterns match keeps the place of the first. */
var modules = Object.assign(
  {},
  import.meta.glob<ViewModule>("./views/initiative.ts", {
    eager: true,
    import: "default",
  }),
  import.meta.glob<ViewModule>("./views/*.ts", {
    eager: true,
    import: "default",
  }),
);

Object.values(modules).concat(extraViews).forEach(register);
