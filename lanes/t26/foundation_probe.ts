// Rows of the original's packages/rpc/src/foundation.ts: events, disposables, the cancellation token.
//
//   HOME=$PWD/lanes/t26/scratch/home ./x js lanes/t26/foundation_probe.ts small
//   HOME=$PWD/lanes/t26/scratch/home ./x js lanes/t26/foundation_probe.ts record
//
// One row is one named case: `trace` lists in their order what the case called and saw. The cases
// `test-*` are those of the original's own test file, the others ask what that file leaves open.
// An error is written by its name alone, never by its text, which is the engine's.
import { existsSync, writeFileSync } from "node:fs";

const FOUNDATION =
  "/path/to/polybius-dev/ref/ZCodium-build/packages/rpc/src/foundation.ts";
const {
  toDisposable, DisposableStore, Emitter, Event, Relay, EventMultiplexer, CancellationToken,
  CancellationTokenSource,
} = await import(FOUNDATION);

type Say = (text: string) => void;
const cases: [string, (say: Say) => void | Promise<void>][] = [];
const add = (name: string, run: (say: Say) => void | Promise<void>) => cases.push([name, run]);
const attempt = (say: Say, name: string, run: () => void) => {
  try {
    run();
    say(`${name}:ok`);
  } catch (error) {
    say(`${name}:throws ${(error as Error).name}`);
  }
};
const hooks = (say: Say) => ({
  onWillAddFirstListener: () => say("first"),
  onDidRemoveLastListener: () => say("last"),
});

// The cases of packages/rpc/test/foundation.test.ts.
add("test-to-disposable-once", (say) => {
  const d = toDisposable(() => say("fn"));
  d.dispose();
  d.dispose();
});
add("test-store-disposes-all", (say) => {
  const store = new DisposableStore();
  store.add(toDisposable(() => say("1")));
  store.add(toDisposable(() => say("2")));
  store.dispose();
});
add("test-store-add-after-dispose", (say) => {
  const store = new DisposableStore();
  store.dispose();
  store.add(toDisposable(() => say("fn")));
  say("added");
});
add("test-emitter-multiple-listeners", (say) => {
  const emitter = new Emitter();
  emitter.event((v) => say(`a:${v}`));
  emitter.event((v) => say(`b:${v}`));
  emitter.fire(1);
});
add("test-emitter-unsubscribe", (say) => {
  const emitter = new Emitter();
  const d = emitter.event((v) => say(`a:${v}`));
  emitter.fire(1);
  d.dispose();
  emitter.fire(2);
});
add("test-emitter-fire-after-dispose", (say) => {
  const emitter = new Emitter();
  emitter.event((v) => say(`a:${v}`));
  emitter.dispose();
  emitter.fire(1);
});
add("test-emitter-hooks", (say) => {
  const emitter = new Emitter(hooks(say));
  const d1 = emitter.event(() => {});
  say("one");
  const d2 = emitter.event(() => {});
  say("two");
  d1.dispose();
  say("one left");
  d2.dispose();
});
add("test-event-once", (say) => {
  const emitter = new Emitter();
  Event.once(emitter.event)((v) => say(`a:${v}`));
  emitter.fire(1);
  emitter.fire(2);
});
add("test-event-to-promise", async (say) => {
  const emitter = new Emitter(hooks(say));
  const promise = Event.toPromise(emitter.event);
  say("made");
  emitter.fire(1);
  emitter.fire(2);
  say(`value:${await promise}`);
});
add("test-event-filter", (say) => {
  const emitter = new Emitter();
  Event.filter(emitter.event, (n) => n > 2)((v) => say(`a:${v}`));
  for (const v of [1, 3, 2, 5]) emitter.fire(v);
});
add("test-event-map", (say) => {
  const emitter = new Emitter();
  Event.map(emitter.event, (n) => `val:${n}`)((v) => say(v));
  emitter.fire(1);
  emitter.fire(2);
});
add("test-relay-switch", (say) => {
  const one = new Emitter();
  const two = new Emitter();
  const relay = new Relay();
  relay.event((v) => say(`a:${v}`));
  relay.input = one.event;
  one.fire(1);
  relay.input = two.event;
  one.fire(2);
  two.fire(3);
});
add("test-multiplexer", (say) => {
  const one = new Emitter();
  const two = new Emitter();
  const mux = new EventMultiplexer();
  mux.add(one.event);
  mux.add(two.event);
  mux.event((v) => say(`a:${v}`));
  one.fire(1);
  two.fire(2);
});
add("test-cancel-once", (say) => {
  const source = new CancellationTokenSource();
  source.token.onCancellationRequested(() => say("cancelled"));
  source.cancel();
  source.cancel();
});

// Disposables beyond the test file.
add("disposable-throws", (say) => {
  const d = toDisposable(() => {
    say("fn");
    throw new RangeError("x");
  });
  attempt(say, "one", () => d.dispose());
  attempt(say, "two", () => d.dispose());
});
add("store-same-item-twice", (say) => {
  const store = new DisposableStore();
  const item = { dispose: () => say("item") };
  store.add(item);
  store.add(item);
  store.dispose();
  store.dispose();
});
add("store-add-answers-the-item", (say) => {
  const store = new DisposableStore();
  const item = { dispose: () => say("item") };
  say(`same:${store.add(item) === item}`);
});
add("store-item-throws", (say) => {
  const store = new DisposableStore();
  store.add({ dispose: () => say("1") });
  store.add({ dispose: () => { say("2"); throw new RangeError("x"); } });
  store.add({ dispose: () => say("3") });
  attempt(say, "one", () => store.dispose());
  attempt(say, "two", () => store.dispose());
});
add("store-add-during-dispose", (say) => {
  const store = new DisposableStore();
  store.add({ dispose: () => {
    say("1 begins");
    store.add({ dispose: () => say("late") });
    say("1 ends");
  } });
  store.add({ dispose: () => say("2") });
  store.dispose();
});

// The emitter beyond the test file.
add("ignored-handle-keeps-listener", (say) => {
  const emitter = new Emitter();
  emitter.event((v) => say(`a:${v}`));
  emitter.fire(1);
  emitter.fire(2);
});
add("order-after-removal", (say) => {
  const emitter = new Emitter();
  const a = (v: number) => say(`a:${v}`);
  const d = emitter.event(a);
  emitter.event((v) => say(`b:${v}`));
  emitter.fire(1);
  d.dispose();
  emitter.event(a);
  emitter.fire(2);
});
add("same-listener-twice", (say) => {
  const emitter = new Emitter(hooks(say));
  const a = (v: number) => say(`a:${v}`);
  const d1 = emitter.event(a);
  const d2 = emitter.event(a);
  emitter.fire(1);
  d1.dispose();
  emitter.fire(2);
  d2.dispose();
  say("end");
});
add("stale-handle-removes-the-same-listener", (say) => {
  const emitter = new Emitter(hooks(say));
  const a = (v: number) => say(`a:${v}`);
  const d1 = emitter.event(a);
  const d2 = emitter.event(a);
  d1.dispose();
  emitter.event(a);
  emitter.fire(1);
  d2.dispose();
  emitter.fire(2);
});
add("listener-removes-itself", (say) => {
  const emitter = new Emitter(hooks(say));
  const d = emitter.event((v) => {
    say(`a:${v}`);
    d.dispose();
  });
  emitter.event((v) => say(`b:${v}`));
  emitter.fire(1);
  emitter.fire(2);
});
add("only-listener-removes-itself", (say) => {
  const emitter = new Emitter(hooks(say));
  const d = emitter.event((v) => {
    say(`a begins:${v}`);
    d.dispose();
    say(`a ends:${v}`);
  });
  emitter.fire(1);
  emitter.fire(2);
});
add("listener-removes-a-later-one", (say) => {
  const emitter = new Emitter();
  emitter.event((v) => {
    say(`a:${v}`);
    later.dispose();
  });
  const later = emitter.event((v) => say(`b:${v}`));
  emitter.fire(1);
  emitter.fire(2);
});
add("listener-adds-another", (say) => {
  const emitter = new Emitter();
  emitter.event((v) => {
    say(`a:${v}`);
    if (v === 1) emitter.event((w) => say(`new:${w}`));
  });
  emitter.event((v) => say(`b:${v}`));
  emitter.fire(1);
  emitter.fire(2);
});
add("listener-fires-again", (say) => {
  const emitter = new Emitter();
  emitter.event((v) => {
    say(`a:${v}`);
    if (v === 1) emitter.fire(2);
  });
  emitter.event((v) => say(`b:${v}`));
  emitter.fire(1);
});
add("listener-disposes-the-emitter", (say) => {
  const emitter = new Emitter(hooks(say));
  emitter.event((v) => {
    say(`a:${v}`);
    emitter.dispose();
  });
  emitter.event((v) => say(`b:${v}`));
  emitter.fire(1);
  emitter.fire(2);
});
add("listener-throws", (say) => {
  const emitter = new Emitter();
  emitter.event((v) => say(`a:${v}`));
  emitter.event((v) => {
    say(`b:${v}`);
    if (v === 1) throw new RangeError("x");
  });
  emitter.event((v) => say(`c:${v}`));
  attempt(say, "fire 1", () => emitter.fire(1));
  attempt(say, "fire 2", () => emitter.fire(2));
});
add("first-again-after-last", (say) => {
  const emitter = new Emitter(hooks(say));
  emitter.event(() => {}).dispose();
  emitter.event(() => {}).dispose();
});
add("handle-disposed-twice", (say) => {
  const emitter = new Emitter(hooks(say));
  const d = emitter.event(() => {});
  d.dispose();
  d.dispose();
  say("end");
});
add("handle-after-emitter-dispose", (say) => {
  const emitter = new Emitter(hooks(say));
  const d1 = emitter.event(() => {});
  const d2 = emitter.event(() => {});
  emitter.dispose();
  say("emitter disposed");
  d1.dispose();
  say("one");
  d2.dispose();
  say("two");
});
add("listen-after-emitter-dispose", (say) => {
  const emitter = new Emitter(hooks(say));
  emitter.dispose();
  const d = emitter.event((v) => say(`a:${v}`));
  emitter.fire(1);
  d.dispose();
  say("end");
});
add("first-hook-fires", (say) => {
  const emitter = new Emitter({ onWillAddFirstListener: () => { say("first"); emitter.fire(7); } });
  emitter.event((v) => say(`a:${v}`));
  say("end");
});
add("first-hook-throws", (say) => {
  const emitter = new Emitter({
    onWillAddFirstListener: () => { say("first"); throw new RangeError("x"); },
  });
  attempt(say, "one", () => { emitter.event((v) => say(`a:${v}`)); });
  attempt(say, "two", () => { emitter.event((v) => say(`b:${v}`)); });
  emitter.fire(1);
});

// The functions of the namespace Event beyond the test file.
add("none", (say) => {
  const d = Event.None(() => say("called"));
  d.dispose();
  d.dispose();
  say("end");
});
add("once-order-and-hooks", (say) => {
  const emitter = new Emitter(hooks(say));
  const d = Event.once(emitter.event)((v) => say(`a:${v}`));
  emitter.fire(1);
  say("fired");
  d.dispose();
  say("end");
});
add("once-disposed-before-the-fire", (say) => {
  const emitter = new Emitter(hooks(say));
  Event.once(emitter.event)((v) => say(`a:${v}`)).dispose();
  emitter.fire(1);
});
add("once-listener-fires-again", (say) => {
  const emitter = new Emitter();
  Event.once(emitter.event)((v) => {
    say(`a:${v}`);
    if (v === 1) emitter.fire(2);
  });
  emitter.fire(1);
});
add("once-fired-while-subscribing", (say) => {
  const emitter = new Emitter({
    onWillAddFirstListener: () => { say("first"); emitter.fire(7); },
    onDidRemoveLastListener: () => say("last"),
  });
  attempt(say, "subscribe", () => { Event.once(emitter.event)((v) => say(`a:${v}`)); });
  attempt(say, "fire", () => emitter.fire(8));
});
add("filter-and-map-pass-the-handle", (say) => {
  const emitter = new Emitter(hooks(say));
  const event = Event.map(Event.filter(emitter.event, (n) => n !== 2), (n) => n * 10);
  const d = event((v) => say(`a:${v}`));
  for (const v of [1, 2, 3]) emitter.fire(v);
  d.dispose();
  emitter.fire(4);
});

// Relay and EventMultiplexer beyond the test file.
add("relay-hooks-of-the-inputs", (say) => {
  const named = (name: string) => new Emitter({
    onWillAddFirstListener: () => say(`${name} first`),
    onDidRemoveLastListener: () => say(`${name} last`),
  });
  const one = named("one");
  const two = named("two");
  const relay = new Relay();
  relay.input = one.event;
  relay.input = two.event;
  relay.event((v) => say(`a:${v}`));
  two.fire(1);
  relay.dispose();
  two.fire(2);
  say("disposed");
  relay.input = one.event;
  one.fire(3);
});
add("multiplexer-hooks-of-the-sources", (say) => {
  const named = (name: string) => new Emitter({
    onWillAddFirstListener: () => say(`${name} first`),
    onDidRemoveLastListener: () => say(`${name} last`),
  });
  const one = named("one");
  const two = named("two");
  const three = named("three");
  const mux = new EventMultiplexer();
  mux.event((v) => say(`a:${v}`));
  const d = mux.add(one.event);
  mux.add(two.event);
  d.dispose();
  one.fire(1);
  two.fire(2);
  mux.dispose();
  say("disposed");
  mux.add(three.event);
  three.fire(3);
});
add("multiplexer-disposed-twice", (say) => {
  const mux = new EventMultiplexer();
  mux.add(() => ({ dispose: () => say("source") }));
  mux.dispose();
  mux.dispose();
});

// The cancellation token beyond the test file.
add("token-none", (say) => {
  say(`requested:${CancellationToken.None.isCancellationRequested}`);
  CancellationToken.None.onCancellationRequested(() => say("called")).dispose();
});
add("token-after-cancel", (say) => {
  const source = new CancellationTokenSource();
  const token = source.token;
  say(`requested:${token.isCancellationRequested}`);
  token.onCancellationRequested(() => say(`called, requested:${token.isCancellationRequested}`));
  source.cancel();
  say(`requested:${token.isCancellationRequested}`);
  token.onCancellationRequested(() => say("late"));
  say(`same:${source.token === token}`);
});
add("token-first-asked-after-cancel", (say) => {
  const source = new CancellationTokenSource();
  source.cancel();
  say(`requested:${source.token.isCancellationRequested}`);
  source.token.onCancellationRequested(() => say("late"));
  source.cancel();
});
add("source-disposed-then-cancelled", (say) => {
  const source = new CancellationTokenSource();
  source.token.onCancellationRequested(() => say("called"));
  source.dispose();
  source.cancel();
  say("end");
});

const SMALL = ["test-emitter-hooks", "listener-throws", "once-fired-while-subscribing"];
const rows: object[] = [{ kind: "meta", engine: "bun", file: "packages/rpc/src/foundation.ts" }];
const mode = process.argv[2];
for (const [name, run] of cases) {
  if (mode !== "record" && !SMALL.includes(name)) continue;
  const trace: string[] = [];
  await run((text) => trace.push(text));
  rows.push({ kind: "case", name, trace });
}
if (mode === "record") {
  const out = new URL("./foundation_probe.out", import.meta.url).pathname;
  if (existsSync(out)) throw new Error("the record stands already");
  const text = rows.map((row) => `${JSON.stringify(row)}\n`).join("");
  if (/[^\x20-\x7e\n]/.test(text)) throw new Error("the record is not ASCII");
  writeFileSync(out, text);
  console.log(`${rows.length} rows, ${new Set(cases.map(([name]) => name)).size} names`);
} else {
  for (const row of rows.slice(1) as { name: string; trace: string[] }[]) {
    console.log(row.name, row.trace.join(" | "));
  }
}
