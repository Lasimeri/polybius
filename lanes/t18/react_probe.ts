// Lane t18 run 15: what the probes of the original's terminal components share. A component is
// called as a function under a small hook runtime (React's own dispatcher slot), its element tree
// is expanded, and the text rows are read from it. No renderer, no terminal.
export const TUI = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/tui";
const ReactModule = await import(`${TUI}/node_modules/react/index.js`).catch(() => import("react"));
export const React = ReactModule.default ?? ReactModule;
type Any = any;

const internals = (React as Any).__CLIENT_INTERNALS_DO_NOT_USE_OR_WARN_USERS_THEY_CANNOT_UPGRADE;

/** A host for one component or hook: slots for its hooks, effects run after each call. */
export class Host {
  slots: Any[] = [];
  at = 0;
  dirty = false;
  effects: (() => void)[] = [];
  constructor(public dimensions = { width: 120, height: 40 }) {}
  slot(make: () => Any) {
    if (this.at === this.slots.length) this.slots.push(make());
    return this.slots[this.at++];
  }
  same(a: Any[] | undefined, b: Any[] | undefined) {
    return !!a && !!b && a.length === b.length && a.every((v, i) => Object.is(v, b[i]));
  }
  dispatcher(): Any {
    const useMemo = (make: () => Any, deps?: Any[]) => {
      const slot = this.slot(() => ({}));
      if (!this.same(slot.deps, deps)) Object.assign(slot, { deps, value: make() });
      return slot.value;
    };
    const useEffect = (run: () => Any, deps?: Any[]) => {
      const slot = this.slot(() => ({}));
      if (deps && this.same(slot.deps, deps)) return;
      slot.deps = deps;
      this.effects.push(() => {
        slot.stop?.();
        slot.stop = run();
      });
    };
    const useReducer = (reduce: Any, initial: Any, init?: Any) => {
      const slot = this.slot(() => {
        const made: Any = { value: init ? init(initial) : initial };
        made.set = (action: Any) => {
          const next = reduce(made.value, action);
          if (!Object.is(next, made.value)) {
            made.value = next;
            this.dirty = true;
          }
        };
        return made;
      });
      return [slot.value, slot.set];
    };
    return {
      useCallback: (fn: Any, deps: Any[]) => useMemo(() => fn, deps),
      // The renderer's context holds nulls outside a renderer: here it has the dimensions.
      useContext: (context: Any) => {
        const value = context._currentValue;
        if (value && !("renderer" in value && value.renderer === null)) return value;
        return { renderer: { ...this.dimensions, on() {}, off() {} }, keyHandler: { on() {}, off() {} } };
      },
      useDebugValue() {}, useEffect, useInsertionEffect: useEffect, useLayoutEffect: useEffect, useMemo, useReducer,
      useEffectEvent: (fn: Any) => fn,
      useRef: (initial: Any) => this.slot(() => ({ current: initial })),
      useState: (initial: Any) =>
        useReducer((v: Any, a: Any) => (typeof a === "function" ? a(v) : a), typeof initial === "function" ? initial() : initial),
      useSyncExternalStore: (_: Any, get: () => Any) => get(),
    };
  }
  /** Calls `fn` until no state changes any more. */
  render<T>(fn: () => T): T {
    for (let round = 0; ; round++) {
      if (round > 50) throw new Error("too many renders");
      this.at = 0;
      this.dirty = false;
      const before = internals.H;
      internals.H = this.dispatcher();
      let result: T;
      try {
        result = fn();
      } finally {
        internals.H = before;
      }
      for (const effect of this.effects.splice(0)) effect();
      if (!this.dirty) return result;
    }
  }
}

export type Tree = { type: string; props: Any; children: (Tree | string)[] };
/** The element tree with every function component called (each under a host of its own). */
export function expand(node: Any, dimensions?: Any): (Tree | string)[] {
  if (node === null || node === undefined || typeof node === "boolean") return [];
  if (typeof node === "string" || typeof node === "number") return [String(node)];
  if (Array.isArray(node)) return node.flatMap((child) => expand(child, dimensions));
  if (typeof node.type === "function")
    return expand(new Host(dimensions).render(() => node.type(node.props)), dimensions);
  if (typeof node.type !== "string") return expand(node.props.children, dimensions);
  const { children, ...props } = node.props;
  return [{ type: node.type, props: { ...props, ...(node.key !== null ? { key: node.key } : {}) }, children: expand(children, dimensions) }];
}
/** Every `text` element: its text, colour, whether it or a box around it takes a click, and the
 * background of the nearest box that takes a click. */
export function textRows(nodes: (Tree | string)[], click = false, background: string | null = null): Any[] {
  return nodes.flatMap((node) => {
    if (typeof node === "string") return [];
    const own = click || typeof node.props.onMouseUp === "function" || typeof node.props.onMouseDown === "function";
    if (node.type === "text") return [[node.children.join(""), node.props.style?.fg ?? node.props.fg ?? null, own, background]];
    return textRows(node.children, own, own ? (node.props.style?.backgroundColor ?? background) : background);
  });
}
export const find = (nodes: (Tree | string)[], test: (tree: Tree) => boolean): Tree | undefined => {
  for (const node of nodes) {
    if (typeof node === "string") continue;
    if (test(node)) return node;
    const below = find(node.children, test);
    if (below) return below;
  }
  return undefined;
};
