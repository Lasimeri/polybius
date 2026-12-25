// Rows of the original for system/sshConfigAlias.ts.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/ssh_config_alias_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/ssh_config_alias_probe.mjs record
//
// NOTHING is started and no file is read: the original's imports of node:child_process, node:fs,
// node:fs/promises and node:os are resolved to doubles, and its clock and its timer are doubles.
// Each row holds the invented world of its case (`files`: null cannot be read; `globs`: the
// matches, `@THROW@` is an error; `ssh`: what the program answers for an alias) and the calls that
// the doubles took. What node's own `glob` answers is not asked here.
import { existsSync, writeFileSync } from "node:fs";
import { registerHooks } from "node:module";
import { fileURLToPath } from "node:url";

await import("../t23/node_ts_hooks.mjs");
const out = fileURLToPath(new URL("./ssh_config_alias_probe.out", import.meta.url));
const taken = existsSync(out);
const HOME = "/invented/home";
const ROOT = `${HOME}/.ssh/config`;
const rows = [{ kind: "meta", node: process.version }];

let world = {};
let calls = [];
let running = 0;
let mostAtOnce = 0;
let now = 1_000_000;
const timers = [];
const doubles = {
  homedir: () => HOME,
  existsSync(path) {
    calls.push(["exists", path]);
    return path in world.files || (world.exists ?? []).includes(path);
  },
  async readFile(path, encoding) {
    calls.push(["read", path, encoding]);
    const text = world.files[path];
    if (typeof text !== "string") throw new Error("refused");
    return text;
  },
  async *glob(pattern) {
    calls.push(["glob", pattern]);
    for (const match of world.globs?.[pattern] ?? []) {
      if (match === "@THROW@") throw new Error("refused");
      yield match;
    }
  },
  spawn(program, args, options) {
    const { env, ...others } = options;
    const { SSH_ASKPASS_REQUIRE, SSH_ASKPASS, DISPLAY, ...rest } = env;
    const kept = Object.entries(process.env).every(([key, value]) => key === "SSH_ASKPASS_REQUIRE" || key === "SSH_ASKPASS" || key === "DISPLAY" || rest[key] === value);
    calls.push(["spawn", program, args, others, { SSH_ASKPASS_REQUIRE, SSH_ASKPASS, DISPLAY }, kept]);
    running += 1;
    mostAtOnce = Math.max(mostAtOnce, running);
    const heard = {};
    const child = {
      stdout: { on: (name, listener) => (heard[name] = listener) },
      on: (name, listener) => (heard[name] = listener),
      kill: () => calls.push(["kill"]),
    };
    const answer = world.ssh?.[args.at(-1)] ?? { code: 0, chunks: [] };
    const index = timers.length;
    setImmediate(() => {
      running -= 1;
      if (answer.error) return heard.error(new Error("refused"));
      for (const chunk of answer.chunks ?? []) heard.data(Buffer.from(typeof chunk === "string" ? chunk : chunk[0].repeat(chunk[1])));
      if (answer.hangs) return timers[index]();
      heard.close(answer.code);
    });
    return child;
  },
};
globalThis.sshDoubles = doubles;
const NAMES = { "node:child_process": ["spawn"], "node:fs": ["existsSync"], "node:fs/promises": ["glob", "readFile"], "node:os": ["homedir"] };
registerHooks({
  resolve: (specifier, context, next) => NAMES[specifier] && context.parentURL?.endsWith("/sshConfigAlias.ts")
    ? { url: `data:text/javascript,${NAMES[specifier].map((name) => `export const ${name} = globalThis.sshDoubles.${name};`).join("")}`, format: "module", shortCircuit: true }
    : next(specifier, context),
});
const { listSSHConfigAliasesFromLocalConfig } = await import("/path/to/polybius-dev/ref/ZCodium-build/packages/services/src/system/sshConfigAlias.ts");

const real = { now: Date.now, setTimeout: globalThis.setTimeout, clearTimeout: globalThis.clearTimeout, path: process.env.PATH };
const ask = async (given) => {
  world = given;
  calls = [];
  mostAtOnce = 0;
  if (given.path === undefined) delete process.env.PATH;
  else process.env.PATH = given.path;
  Date.now = () => now;
  globalThis.setTimeout = (run, wait) => (calls.push(["timer", wait]), timers.push(run));
  globalThis.clearTimeout = () => {};
  try {
    return { world: given, answer: await listSSHConfigAliasesFromLocalConfig(), calls, mostAtOnce };
  } finally {
    Object.assign(Date, { now: real.now });
    Object.assign(globalThis, { setTimeout: real.setTimeout, clearTimeout: real.clearTimeout });
    process.env.PATH = real.path;
  }
};
const row = async (kind, given) => {
  now += 1_000_000;
  rows.push({ kind, ...(await ask(given)) });
};

// `config`: files alone, for there is no PATH and so no program.
const config = (text, more = {}) => row("config", { files: { [ROOT]: text, ...more.files }, globs: more.globs });
await row("config", { files: {} });
await row("config", { files: { [ROOT]: null } });
for (const text of ["", "\n\n# only\n", "Host a", "host a\r\nHOSTNAME b\r\nport 23\r\nUser u\r\nIdentityFile /k", "Port 24\nUser first\nHost a\n  Port 25\n  User second\nHost *\n  HostName h", "Host a\nHost a\nPort 1", "Host a b\nHost c\nHost\nHost d", "Match host a\n  Port 26\nHost a", "Host=a\nHost = b", "Host a\nHostName=b"]) await config(text);
// The tokens and the comments, seen through a host's name.
for (const value of [
  "b # c", "b#c", "\"b # c\"", "'b # c' d", "b\\# c", "b\\ c", "b\\\\c", "b\\c", "b\\", "\"b\\", "\"b\\\"c\"", "\"b\\'c\"", "'b\\'c'", "\"b\\\\c\"", "\"b\\c\"", "\"b c", "a\"b c\"d", "\"\"", "\"  \"", "b  c\td", "\u00a0b\u3000c", "\\\"b\\'", "b\u2028c", "b\rc", "\"b\\\" # c",
]) await config(`Host a\n  HostName ${value}`);
// Which patterns are aliases, and which blocks count for one.
for (const pattern of ["*", "!a", "a*", "a?", "a[b", "a]b", "\"a\\\\b\"", "\" a \"", "\"a b\"", "\"\"", "-oX", "%h", "a.b", "\u00e9", "\\#a", "A"]) await config(`Host ${pattern}\n  Port 27`);
for (const patterns of ["*", "a*", "a?c", "a??c", "*c", "!abc *", "* !abc", "!x *", "!", "! *", "!*", "a.c", "a+c*", "(*", "[a]*", "abc\\\\*", "ABC", "\" abc \"", "\"\" abc", "a*b*c", "x abc", "$*", "{abc,x}", "|*", "^abc*"]) await config(`Host abc\nHost ${patterns}\n  Port 28`);
for (const [alias, patterns] of [["a\ud834\udd1eb", "a?b"], ["a\ud834\udd1eb", "a??b"], ["a\ud834\udd1eb", "a*b"], ["\"a\u2028b\"", "a*b"], ["\"a\u2028b\"", "a?b"], ["a+b", "a+*"], ["a.b", "a.*"], ["axb", "a.*"], ["a$b", "a$*"]]) await config(`Host ${alias}\nHost ${patterns}\n  Port 29`);
// The first value that holds wins.
for (const port of ["22", "0", "-1", "+22", "65535", "65536", "22abc", "0x16", "1e3", "22.9", "abc", "\" 22 \"", "00022", "22 23"]) await config(`Host a\n  Port ${port}\n  Port 30`);
await config("Host a\n  HostName \"\"\n  HostName b\n  HostName c\n  User \" \"\n  User u\n  User v\n  IdentityFile \" \"\n  IdentityFile /k\n  IdentityFile /l");
for (const path of ["~", "~/k", "~\\\\k", "~user/k", "%d", "%d/k", "\"%d\\\\k\"", "%dk", "~/../k", "~/", "\" ~/k \"", "k", "none", "%h"]) await config(`Host a\n  IdentityFile ${path}`);
await config(`${Array.from({ length: 203 }, (_, index) => `Host a${index}`).join("\n")}`);
// Include.
const at = (name) => `${HOME}/.ssh/${name}`;
await config("Include one two\nHost r\n  Port 31", { files: { [at("one")]: "Host b\nHostName x", [at("two")]: "Host c" } });
await config("Host r\nInclude one\n  Port 32\nHost s", { files: { [at("one")]: "Port 33\nHost b\nPort 34" } });
await config("Include one one ./one sub/../one", { files: { [at("one")]: "Host b" } });
await config("Include missing", {});
await config("Include one\nHost a", { files: { [at("one")]: null } });
await config("Include one\nHost a", { files: { [at("one")]: "Include config\nHost b" } });
await config("Include ~/x %d/y /abs/z \"\" \" \"", { files: { [`${HOME}/x`]: "Host x", [`${HOME}/y`]: "Host y", "/abs/z": "Include w\nHost z", "/abs/w": "Host w" } });
await config("Include", {});
await config("Include d0", { files: Object.fromEntries(Array.from({ length: 11 }, (_, index) => [at(`d${index}`), `Include d${index + 1}\nHost d${index}`])) });
await config("Include config.d/*", { files: { [at("config.d/b")]: "Host b", [at("config.d/a")]: "Host a" }, globs: { [at("config.d/*")]: [at("config.d/b"), at("config.d/a"), at("config.d/b"), at("config.d/none")] } });
await config("Include p* one", { files: { [at("p1")]: "Host p1", [at("p2")]: "Host p2", [at("one")]: "Host one" }, globs: { [at("p*")]: [at("p1"), "@THROW@", at("p2")] } });
await config("Include p? q[ab]", { globs: { [at("p?")]: ["@THROW@"] } });
await config("Include {one,two}", { files: { [at("{one,two}")]: "Host braces" } });
await config("Include one p*", { files: { [at("one")]: "Host one" }, globs: { [at("p*")]: [at("one")] } });

// `ssh`: with a program.
const BIN = "/invented/bin";
const ssh = (text, more) => row("ssh", { files: { [ROOT]: text }, exists: [`${BIN}/ssh`], path: BIN, ...more });
const TEXT = "Host a\n  HostName h\n  Port 35\n  User u\n  IdentityFile ~/k";
await ssh(TEXT, {});
await ssh("Host *\n  Port 36", {});
await ssh("Host a", { ssh: { a: { code: 0, chunks: ["hostname b\nport 37\nuser v\nidentityfile ~/other\n"] } } });
await ssh(TEXT, { ssh: { a: { code: 0, chunks: ["host", "name b\nport 0\nuser\n"] } } });
for (const text of ["HostName b\r\n  PORT\t38 \r\nuser  a b ", "hostname\nport x\nport 39\nport 40", "hostname b\nhostname c\nuser v\nuser w", "hostname  \nuser", "\u00a0hostname\u3000b\n", "\n", "nothing here", "hostname b\u2028c", "hostnameb c", "hostname \u00e9"]) await ssh(TEXT, { ssh: { a: { code: 0, chunks: [text] } } });
for (const answer of [{ error: true }, { code: 1, chunks: ["hostname b\n"] }, { code: null, chunks: ["hostname b\n"] }, { hangs: true, chunks: ["hostname b\n"] }]) await ssh(TEXT, { ssh: { a: answer } });
for (const count of [127_990, 127_989, 127_988]) await ssh(TEXT, { ssh: { a: { code: 0, chunks: [["x", count], "\nhostname b"] } } });
await ssh("Host a\nHost -oX\nHost b\nHost c\nHost d", { ssh: { b: { error: true }, c: { code: 0, chunks: ["port 41"] }, "-oX": { code: 0, chunks: ["user v"] } } });
for (const [path, exists] of [["", [`${BIN}/ssh`]], [` : ${BIN} :/other`, [`${BIN}/ssh`, "/other/ssh"]], ["/other/:x", ["/other/ssh"]], ["x/../y", ["y/ssh"]], ["/none", []]]) await ssh("Host a", { path, exists });

// `cache`: calls one after the other, each with the time since the first.
now += 1_000_000;
const start = now;
const steps = [];
for (const [after, given] of [
  [0, { files: { [ROOT]: "Host a" } }], [1, { files: { [ROOT]: "Host b" } }], [29_999, { files: {} }], [30_000, { files: { [ROOT]: "Host c" } }], [59_999, { files: {} }],
  [60_000, { files: {} }], [89_999, { files: { [ROOT]: "Host d" } }], [90_000, { files: { [ROOT]: "" } }], [119_999, { files: { [ROOT]: "Host e" } }], [120_000, { files: { [ROOT]: "Host f" } }], [100_000, { files: {} }],
]) {
  now = start + after;
  steps.push({ after, ...(await ask(given)) });
}
rows.push({ kind: "cache", steps });
// A caller's change to an answer does not reach the cache.
now += 1_000_000;
const first = await ask({ files: { [ROOT]: "Host a" } });
first.answer[0].alias = "changed";
rows.push({ kind: "copy", second: (await ask({ files: {} })).answer });

const ascii = (value) => JSON.stringify(value).replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`);
const lines = rows.map(ascii);
const leaks = lines.filter((line) => /1TB|\/media\/|\/home\/(?!\.ssh|x|y|k|config|"|\.\.)/.test(line)).length;
const counts = Object.entries(Object.groupBy(rows, ({ kind }) => kind)).map(([kind, group]) => `${group.length} ${kind}`).join(", ");
const summary = `rows ${rows.length} (${counts}), leaks ${leaks}, longest line ${Math.max(...lines.map((line) => line.length))}`;
if (process.argv[2] === "small") {
  const glob = rows.find(({ calls: taken }) => taken?.some(([name]) => name === "glob"));
  const hang = rows.find(({ world: given }) => given?.ssh?.a?.hangs);
  console.log(ascii(glob));
  console.log(ascii({ answer: hang.answer, calls: hang.calls, mostAtOnce: hang.mostAtOnce }));
  console.log(ascii(rows.at(-2).steps.map(({ after, answer, calls: taken }) => [after, answer.map(({ alias }) => alias).join(), taken.length])));
  console.log(ascii(rows.at(-1)));
  console.log(summary);
} else if (process.argv[2] === "record") {
  if (taken || leaks > 0) {
    console.log(`not written: exists ${taken}, leaks ${leaks}`);
    process.exitCode = 1;
  } else {
    writeFileSync(out, `${lines.join("\n")}\n`);
    console.log(summary);
  }
}
