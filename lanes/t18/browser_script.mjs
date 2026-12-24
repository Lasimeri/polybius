// Lane t18: the library (playwright-core) as a script plays it to the original's browser adapter. The
// Rust tests play the same script with `scripted::ScriptedLibrary` in
// crates/zc-adapters/src/browser/executable.rs. No browser, no process, no network.
//
// A script holds for each `object.method` a list of answers; the last one stays. An answer is an
// object with one of `value`, `object` (a name), `list`, `entries` ([key, answer] pairs), `bytes`
// (their text) and `throws` ({ name?, message }), or none for `undefined`; its events `emit`
// ([{ object, event, argument }]) come first. `sets` ({ "object.method": answers }) replaces answers of
// other methods before that, their count starts anew. `wait` (a name) keeps all of it back until the
// test calls `letGo(name)`; `never: true` gives no answer at all, its `sets` and `emit` come at once.
import { resolve } from "node:path";

/** Stops a probe whose home is not a scratch home, or that does not run under node. */
export function guard(name) {
  const here = import.meta.dirname;
  if (!process.env.HOME || !`${resolve(process.env.HOME)}/`.startsWith(`${here}/scratch/`)) {
    console.error(`${name}: HOME must lie under lanes/t18/scratch/`);
    process.exit(78);
  }
  if (process.versions.bun) {
    console.error(`${name}: this record is node's`);
    process.exit(1);
  }
  const base = resolve(here, "../../..");
  return {
    here,
    adapter: `${base}/ref/ZCodium-build/apps/zcode-cli/packages/adapters/dist/browser`,
  };
}

/** One JSON object per line, ASCII. */
export const asLine = (row) =>
  JSON.stringify(row).replace(
    /[\u007f-\uffff]/g,
    (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`,
  );

// What the library answers at once, without a promise.
const AT_ONCE = new Set([
  "asElement", "browser", "context", "contexts", "defaultValue", "executablePath", "first", "getByText",
  "isClosed", "isConnected", "last", "locator", "message", "nth", "pages", "type", "url", "viewportSize",
]);
// What is a property that holds an object, and no method.
const PROPERTIES = new Set(["mouse", "keyboard"]);

/** `texts` collects the source texts of the functions for the page; the log holds their index. */
export function scriptedLibrary(script, texts = []) {
  const objects = new Map();
  const names = new Map();
  const asked = new Map();
  const listeners = [];
  const log = [];
  const current = { ...script };
  const gates = new Map();

  const logged = (argument) => {
    if (names.has(argument)) return { object: names.get(argument) };
    if (typeof argument === "function") {
      const text = argument.toString();
      if (!texts.includes(text)) texts.push(text);
      return { text: texts.indexOf(text) };
    }
    return argument === undefined ? null : JSON.parse(JSON.stringify(argument));
  };
  const valueOf = (answer) => {
    if (answer.throws) {
      const error = new Error(answer.throws.message);
      if (answer.throws.name) error.name = answer.throws.name;
      throw error;
    }
    if ("value" in answer) return structuredClone(answer.value);
    if ("object" in answer) return object(answer.object);
    if ("list" in answer) return answer.list.map(valueOf);
    if ("entries" in answer) return new Map(answer.entries.map(([key, one]) => [key, valueOf(one)]));
    if ("bytes" in answer) return Buffer.from(answer.bytes);
    return undefined;
  };
  const emit = (name, event, argument) => {
    const value = valueOf(argument);
    for (const one of listeners.filter((it) => it.name === name && it.event === event)) one.listener(value);
  };
  const call = (key, method, argumentList) => {
    log.push({ call: key, arguments: argumentList.map(logged) });
    const count = (asked.get(key) ?? 0) + 1;
    asked.set(key, count);
    const answers = current[key];
    const answer = answers?.[count - 1] ?? answers?.at(-1) ?? { throws: { message: `The script has no ${key}` } };
    if (answer.wait) {
      return gate(answer.wait).promise.then(() => {
        happen(answer);
        return valueOf(answer);
      });
    }
    happen(answer);
    if (AT_ONCE.has(method)) return valueOf(answer);
    if (answer.never) return new Promise(() => undefined);
    return (async () => valueOf(answer))();
  };
  const happen = (answer) => {
    set(answer.sets);
    for (const one of answer.emit ?? []) emit(one.object, one.event, one.argument);
  };
  const set = (answers = {}) => {
    for (const [key, value] of Object.entries(answers)) {
      current[key] = value;
      asked.delete(key);
    }
  };
  const gate = (name) => {
    if (!gates.has(name)) gates.set(name, Promise.withResolvers());
    return gates.get(name);
  };
  const letGo = (name) => gate(name).resolve();
  const member = (name, prefix) =>
    new Proxy(
      {},
      {
        get(_, property) {
          // An object of the library is no promise: `await` asks for `then`.
          if (typeof property !== "string" || property === "then" || property === "toJSON") return undefined;
          if (PROPERTIES.has(property)) return member(name, `${prefix}${property}.`);
          if (property === "on") {
            return (event, listener) => {
              log.push({ on: `${name}.${event}` });
              listeners.push({ name, event, listener });
            };
          }
          return (...argumentList) => call(`${name}.${prefix}${property}`, property, argumentList);
        },
      },
    );
  function object(name) {
    if (!objects.has(name)) {
      objects.set(name, member(name, ""));
      names.set(objects.get(name), name);
    }
    return objects.get(name);
  }
  return { object, nameOf: (value) => names.get(value), emit, log, letGo, set };
}
