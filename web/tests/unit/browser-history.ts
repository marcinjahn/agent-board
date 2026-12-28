/* A stand-in for the history, the address and the events of a browser tab that shows the page. As in
   a browser, going back or forward takes effect later, and only a changed hash or an arrival raises
   an event. */

type Kept = { hash: string; state: unknown };

export class BrowserHistory {
  entries: Kept[];
  at = 0;
  /** How often the page added an entry, and went back by itself. */
  pushes = 0;
  returns = 0;
  /** Some browsers leave out `popstate`. */
  popstate: boolean;
  private listeners: Record<string, (() => void)[]> = {};

  constructor(hash = "", { popstate = true } = {}) {
    this.entries = [{ hash, state: null }];
    this.popstate = popstate;
  }

  get location() {
    const current = () => this.entries[this.at];
    return {
      pathname: "/board/",
      search: "",
      get hash() {
        return current().hash;
      },
    };
  }

  get hashes(): string[] {
    return this.entries.map((entry) => entry.hash);
  }

  addEventListener = (type: string, listener: () => void): void => {
    (this.listeners[type] ??= []).push(listener);
  };

  /* ---------- what the page calls ---------- */

  get state(): unknown {
    return this.entries[this.at].state;
  }

  pushState(state: unknown, _title: string, url: string): void {
    this.pushes++;
    this.add({ hash: hashOf(url), state: structuredClone(state) });
  }

  replaceState(state: unknown, _title: string, url?: string): void {
    const hash = url === undefined ? this.location.hash : hashOf(url);
    this.entries[this.at] = { hash, state: structuredClone(state) };
  }

  go(by: number): void {
    this.returns++;
    setTimeout(() => this.travel(by));
  }

  /* ---------- what the user does ---------- */

  travel(by: number): void {
    const before = this.location.hash;
    if (!this.entries[this.at + by]) return;
    this.at += by;
    if (this.popstate) this.raise("popstate");
    if (this.location.hash !== before) this.raise("hashchange");
  }

  type(hash: string): void {
    this.add({ hash, state: null });
    if (this.popstate) this.raise("popstate");
    this.raise("hashchange");
  }

  /* The entries outlast the page, its listeners do not. */
  unload(): void {
    this.listeners = {};
  }

  raise(type: string): void {
    this.listeners[type]?.forEach((listener) => listener());
  }

  private add(entry: Kept): void {
    this.entries.splice(++this.at, Infinity, entry);
  }
}

function hashOf(url: string): string {
  return url.includes("#") ? url.slice(url.indexOf("#")) : "";
}
