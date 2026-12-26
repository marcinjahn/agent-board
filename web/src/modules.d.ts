declare module "virtual:extra-views" {
  const modules: unknown[];
  export default modules;
}

declare module "@xterm/xterm/lib/xterm.js" {
  const xterm: typeof import("@xterm/xterm");
  export default xterm;
}
