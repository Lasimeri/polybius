// Rows of packages/services/src/credential/credentialService.ts for
// crates/zc-services/src/credential/credential_service.rs.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/credential_service_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/credential_service_probe.mjs record
//
// Every case has a data directory of its own below target/t26/probe-scratch; the real home is never
// asked for one. The cipher is this probe's own and hides nothing (`sealed:` before the text), so
// that a row holds the file byte for byte. The store's path is written FILE.
import { chmodSync, existsSync, mkdirSync, readFileSync, readdirSync, statSync, writeFileSync } from "node:fs";
import os from "node:os";
import { dirname, join } from "node:path";

await import("../t23/node_ts_hooks.mjs");
const SERVICES = "/path/to/polybius-dev/ref/ZCodium-build/packages/services/src";
const { createCredentialService } = await import(`${SERVICES}/credential/credentialService.ts`);
const { getAppConfigDir, setDataBaseDir } = await import(`${SERVICES}/paths.ts`);
const { CREDENTIAL_DECRYPT_ERROR_PREFIX } = await import(`${SERVICES}/../../shared/src/oauth.ts`);
const { atomicWritePrivateTextFile, withFileLock } = await import(`${SERVICES}/../../shared/src/node.ts`);

const mode = process.argv[2];
const SCRATCH = `/path/to/polybius-dev/target/t26/probe-scratch/credential-service-${mode}`;
if (existsSync(SCRATCH)) throw new Error("this run's scratch stands already");

const cipherProvider = {
  encrypt: (value) => `sealed:${value}`,
  decrypt(value) {
    if (value === "broken") throw new Error(`${CREDENTIAL_DECRYPT_ERROR_PREFIX}broken`);
    if (value === "failing") throw new Error("the cipher failed");
    return value.startsWith("sealed:") ? value.slice(7) : value;
  },
};

let warnings = [];
console.warn = (_prefix, ...rest) => warnings.push(rest);

/** A data directory of its own; `before` is the store's text, null for none, or "directory". */
const world = (name, before) => {
  setDataBaseDir(join(SCRATCH, name));
  const file = join(getAppConfigDir(), "credentials.json");
  if (!file.startsWith(SCRATCH)) throw new Error("not below the scratch directory");
  if (before === "directory") mkdirSync(file, { recursive: true });
  else if (before !== null) {
    mkdirSync(dirname(file), { recursive: true });
    writeFileSync(file, before);
    chmodSync(file, 0o644);
  }
  warnings = [];
  const events = [];
  const text = () => (existsSync(file) && statSync(file).isFile() ? readFileSync(file, "utf8") : null);
  const onDidMutate = ({ operation, key }) =>
    events.push({
      operation,
      key,
      stored: Object.hasOwn(JSON.parse(text()), key),
      others: readdirSync(dirname(file)).filter((entry) => !entry.startsWith("credentials.json")),
      locked: readdirSync(dirname(file)).some((entry) => entry.includes("lock")),
    });
  const mask = (value) => JSON.parse(JSON.stringify(value).replaceAll(file, "FILE"));
  const after = () => ({
    after: text(),
    mode: text() === null ? null : (statSync(file).mode & 0o777).toString(8),
    files: existsSync(dirname(file)) ? readdirSync(dirname(file)).sort() : null,
    events,
    warnings: mask(warnings),
  });
  return { file, text, after, mask, service: () => createCredentialService({ cipherProvider, onDidMutate }) };
};

const settle = async (promise, mask) => {
  try {
    const value = await promise;
    return { answer: value === undefined ? "nothing" : value };
  } catch (error) {
    return mask({ error: { name: error.name, message: error.message } });
  }
};

/** A guard that refuses at its call number `refuseAt`; 0 never refuses; undefined is no guard. */
const guardOf = (refuseAt) => {
  const guard = { calls: 0 };
  guard.check =
    refuseAt === undefined
      ? undefined
      : () => {
          guard.calls += 1;
          if (guard.calls === refuseAt) throw new Error("invalidated");
        };
  return guard;
};

const play = async (name, before, steps) => {
  const it = world(name, before);
  const service = it.service();
  const played = [];
  for (const [op, key, ...rest] of steps) {
    const value = op === "save" ? rest.shift() : undefined;
    const guard = guardOf(rest[0]);
    const call = {
      load: () => service.load(key),
      save: () => service.save(key, value, guard.check),
      delete: () => service.delete(key, guard.check),
      recover: () => service.recoverUnreadable(key, guard.check),
    }[op];
    played.push({ op, key, value, refuseAt: rest[0], guardCalls: guard.calls, result: await settle(call(), it.mask) });
    played.at(-1).guardCalls = guard.calls;
  }
  return { kind: "case", name, before, steps: played, ...it.after() };
};

const STORE = '{"a":"sealed:1","bad":"broken","fail":"failing","old":"plain","empty":"sealed:"}';
const CORRUPT = {
  "no-json": "{not-json",
  "empty-text": "",
  null: "null",
  list: "[]",
  text: '"text"',
  "value-no-text": '{"a":1}',
  "value-null": '{"a":"1","b":null}',
  "byte-order-mark": '\ufeff{"a":"1"}',
  "text-after": '{"a":"1"} x',
};

const cases = {
  "nothing-there": [null, [["load", "a"], ["recover", "a", 0]]],
  "nothing-there-delete": [null, [["delete", "a"]]],
  "nothing-there-save": [null, [["save", "a", "1"], ["load", "a"]]],
  "order-of-keys": [null, [["save", "b", "1"], ["save", "a", "2"], ["save", "17", "3"], ["save", "b", "4"], ["save", "3", "5"]]],
  "save-beside-others": ['{ "x": "1",\n\n"y":"2" }', [["save", "z", "3"], ["load", "x"]]],
  "delete-one": [STORE, [["delete", "old"], ["load", "old"], ["delete", "never"]]],
  "key-empty": [STORE, [["load", ""], ["save", "", "1"], ["delete", ""], ["recover", "", 0]]],
  "key-blank": [STORE, [["load", " "], ["save", " ", "1"], ["load", " "]]],
  "key-non-ascii": [null, [["save", "\u5bc6\"\\\u0001", "\u00fc\n\u2028"], ["load", "\u5bc6\"\\\u0001"]]],
  "load-each": [STORE, ["a", "bad", "fail", "old", "empty", "never"].map((key) => ["load", key])],
  "save-empty": [STORE, [["save", "a", ""], ["load", "a"]]],
  "old-plain-value-beside-a-save": [STORE, [["save", "a", "2"], ["load", "old"]]],
  "old-plain-value-saved-itself": [STORE, [["load", "old"], ["save", "old", "plain"], ["load", "old"]]],
  "save-over-broken": [STORE, [["save", "bad", "new"], ["load", "bad"]]],
  "recover-each": [STORE, ["a", "fail", "old", "empty", "never", "bad", "bad"].map((key) => ["recover", key, 0])],
  "recover-refused-first": [STORE, [["recover", "bad", 1]]],
  "recover-refused-second": [STORE, [["recover", "bad", 2]]],
  "recover-refused-third": [STORE, [["recover", "bad", 3]]],
  "save-guarded": [STORE, [["save", "a", "2", 0]]],
  "save-refused": [STORE, [["save", "a", "2", 1]]],
  "delete-guarded": [STORE, [["delete", "a", 0]]],
  "delete-refused": [STORE, [["delete", "a", 1]]],
  "key-twice": ['{"a":"1","b":"2","a":"3"}', [["load", "a"], ["save", "c", "4"]]],
  ...Object.fromEntries(
    Object.entries(CORRUPT).map(([name, before]) => [
      `corrupt-${name}`,
      [before, [["load", "a"], ["save", "a", "1", 0], ["delete", "a", 0], ["recover", "a", 0]]],
    ]),
  ),
  "a-directory": ["directory", [["load", "a"], ["save", "a", "1"], ["recover", "a", 0]]],
  "names-of-every-object": [
    '{"a":"1"}',
    [["load", "constructor"], ["load", "__proto__"], ["save", "__proto__", "x"], ["load", "__proto__"], ["recover", "toString", 0]],
  ],
};

/** Runs `act` while another holder has the store's lock; `meanwhile` runs before it lets go. */
const whileLocked = async (it, act, meanwhile) => {
  let release;
  let entered;
  const inside = new Promise((done) => (entered = done));
  const holder = withFileLock(it.file, async () => {
    entered();
    await new Promise((done) => (release = done));
    await meanwhile();
  });
  await inside;
  const result = settle(act(), it.mask);
  release();
  await holder;
  return result;
};

const concurrent = {
  "two-recoveries": async (it) =>
    Promise.all([it.service(), it.service()].map((service) => settle(service.recoverUnreadable("bad", () => {}), it.mask))),
  "repaired-while-waiting": async (it) => [
    await whileLocked(
      it,
      () => it.service().recoverUnreadable("bad", () => {}),
      () => atomicWritePrivateTextFile(it.file, '{"bad":"sealed:repaired"}'),
    ),
  ],
  ...Object.fromEntries(
    ["recover", "save", "delete"].map((op) => [
      `${op}-refused-while-waiting`,
      async (it) => {
        let current = true;
        const guard = () => {
          if (!current) throw new Error("invalidated");
        };
        const service = it.service();
        const act = {
          recover: () => service.recoverUnreadable("bad", guard),
          save: () => service.save("a", "2", guard),
          delete: () => service.delete("a", guard),
        }[op];
        return [await whileLocked(it, act, async () => (current = false))];
      },
    ]),
  ),
  "thirty-saves": async (it) => {
    const service = it.service();
    const numbers = Array.from({ length: 30 }, (_, index) => index);
    return Promise.all(numbers.map((index) => settle(service.save(`key-${index}`, `value-${index}`), it.mask)));
  },
  "eight-loads-of-a-corrupt-store": async (it) => {
    const service = it.service();
    return Promise.all(Array.from({ length: 8 }, () => settle(service.load("a"), it.mask)));
  },
};
const playConcurrent = async (name) => {
  const before = { "thirty-saves": null, "eight-loads-of-a-corrupt-store": "{not-json" };
  const it = world(name, name in before ? before[name] : STORE);
  const results = await concurrent[name](it);
  return { kind: "concurrent", name, before: name in before ? before[name] : STORE, results, ...it.after() };
};

const names = mode === "small" ? ["nothing-there-save", "corrupt-no-json", "recover-each"] : Object.keys(cases);
const rows = [{ kind: "meta", node: process.version }];
for (const name of names) rows.push(await play(name, ...cases[name]));
for (const name of mode === "small" ? ["two-recoveries"] : Object.keys(concurrent)) rows.push(await playConcurrent(name));

const text = `${rows
  .map((row) => JSON.stringify(row))
  .join("\n")
  .replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`)}\n`;
if (mode === "record") {
  const record = new URL("./credential_service_probe.out", import.meta.url);
  if (existsSync(record)) throw new Error("the record stands and is not rewritten");
  writeFileSync(record, text);
}
const hits = (name) => text.split(name).length - 1;
console.log(
  `rows ${rows.length}, steps ${rows.flatMap((row) => row.steps ?? []).length}, bytes ${text.length}, ` +
    `hits of the machine's user name ${hits(os.userInfo().username)}, host name ${hits(os.hostname())}, ` +
    `of a path ${hits("/media/") + hits("probe-scratch") + hits("/home/")}`,
);
if (mode === "small") {
  for (const { name, steps, results, after, mode: bits, files, events, warnings: warned } of rows.slice(1)) {
    const answers = results ?? steps.map(({ result, guardCalls }) => [guardCalls, result]);
    console.log(name, JSON.stringify({ answers, after, bits, files, events, warned }));
  }
}
