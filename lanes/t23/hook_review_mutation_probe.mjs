// Lane t23 run 34, part C3b: `createWorkspaceHookReviewMutationPort` of the ORIGINAL's
// bootstrap/src/app/workspace-hook-review-mutation.ts, its compiled function over real files. The cases are
// those of the original's own test file (tests/workspace-hook-review-mutation.test.ts) and what a reading of
// the file adds.
// Run: HOME=<scratch home> TMPDIR=<scratch> /usr/bin/node lanes/t23/hook_review_mutation_probe.mjs [case ...]
// With names of cases it prints fields of those rows and writes nothing. Taken once under real node, the
// runtime of the original. Two rows hold a text of the engine or of the file system: see `cause`.
// One JSON object per case:
//   { case, node, options, files, steps, answers, commits, after }
//   options:  { cwd, explicit, identity }: the working directory and the explicit project configuration, both
//             under the case's own directory, and the identity the ports are made with ("local:/w" when absent).
//   files:    { name: text } before the first step; every case has a directory .git beside them.
//   steps:    { do: "toggle", item, enabled, identity, commit, background }: `item` is the place of the hook in
//               the REVIEWED snapshot, the one of the files before the first step, or a name that is in none;
//               `identity` replaces that of the reviewed snapshot; every toggle has a port of its own;
//               `commit` is what the callback of the write does: { fails: text } | { held: true } |
//               { writes: { name: text } }; `background`: the next step waits only until the callback is held;
//             { do: "release" }: lets the held callback go on; { do: "write", files };
//             { do: "readOnly", name, on }: takes the right to write from a directory, or gives it back.
//   answers:  one a toggle, in the order of the toggles:
//             { changed, hooks: [{ command, declarationEnabled, configuredEnabled, editable }] }, `changed` when
//               the bundle of the answer is not the reviewed one, or
//             { throws: { name, code, message, cause } }: `cause` only says that there is one. The first twelve
//               characters of a bundle's digest are <reviewed> or <present>, the bundle of the files at the end.
//               SCRATCH stands for the case's directory, and of a temporary file's name only .tmp is kept.
//   commits:  the files' texts seen by each callback of a write, in order.
//   after:    { name: text } of every file at the end, .git left out.
// ASCII. The probe deletes nothing.
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = "/path/to/polybius-dev";
const BUILD = `${ROOT}/ref/ZCodium-build`;
const SCRATCH = `${ROOT}/target/t23/probe-scratch/hook-review-mutation`;
const OUT = fileURLToPath(new URL("./hook_review_mutation_probe.out", import.meta.url));
const only = process.argv.slice(2);
if (process.versions.bun) throw new Error("this probe asks node");
if (!only.length && fs.existsSync(OUT)) throw new Error("the record exists");
await import("./node_ts_hooks.mjs");
const { createWorkspaceHookReviewMutationPort } = await import(`${BUILD}/apps/zcode-cli/packages/bootstrap/dist/app/workspace-hook-review-mutation.js`);
const { buildWorkspaceHookBundleSnapshot, readWorkspaceHookProjectSources } = await import(`${BUILD}/packages/shared/src/workspace-hook-discovery.ts`);

const runtimeRoot = { enabled: true, timeoutMs: 60000, maxOutputBytes: 32768 };
const CONFIG = ".zcode/config.json";
const hook = (command, more = {}) => ({ type: "command", command, ...more });
const config = (...hooks) => `${JSON.stringify({ projectSetting: "keep", hooks: { enabled: true, events: { SessionStart: [{ hooks }] } } }, null, 2)}\n`;
const one = { [CONFIG]: config(hook("echo reviewed", { enabled: true })) };
const toggle = (item = 0, enabled = false, more = {}) => ({ do: "toggle", item, enabled, ...more });

const CASES = {
  "toggle-off": { files: one, steps: [toggle()] },
  "toggle-on-the-second-of-two": {
    files: { [CONFIG]: config(hook("echo one"), hook("echo two", { enabled: false, timeout: 5 })) },
    steps: [toggle(1, true)],
  },
  "toggle-to-what-it-is": { files: one, steps: [toggle(0, true)] },
  "two-at-once-on-one-old-bundle": {
    files: one,
    steps: [toggle(0, false, { background: true, commit: { held: true } }), toggle(0, true, { background: true }), { do: "release" }],
  },
  "the-callback-fails-and-the-next-goes-on": {
    files: one,
    steps: [toggle(0, true, { commit: { fails: "the callback fails" } }), toggle()],
  },
  "another-identity": { files: one, steps: [toggle(0, false, { identity: "local:/other" })] },
  "changed-since-the-review": {
    files: one,
    steps: [{ do: "write", files: { [CONFIG]: config(hook("echo changed")) } }, toggle()],
  },
  "no-json-any-more": { files: one, steps: [{ do: "write", files: { [CONFIG]: "{ no json" } }, toggle()] },
  "no-hooks-any-more": { files: one, steps: [{ do: "write", files: { [CONFIG]: "{}\n" } }, toggle()] },
  "no-json-after-the-write": { files: one, steps: [toggle(0, false, { commit: { writes: { [CONFIG]: "{ no json" } } })] },
  "an-unknown-item": { files: one, steps: [toggle("item-of-nobody")] },
  "a-hook-of-the-root-file": {
    files: { ...one, "zcode.json": config(hook("echo root")) },
    steps: [toggle(0), toggle(1)],
  },
  "an-explicit-configuration": { options: { explicit: "own.json" }, files: { ...one, "own.json": config(hook("echo own")) }, steps: [toggle(1), toggle(0)] },
  "the-directory-takes-no-file": {
    files: one,
    steps: [{ do: "readOnly", name: ".zcode", on: true }, toggle(), { do: "readOnly", name: ".zcode", on: false }],
  },
};

const names = only.length ? only : Object.keys(CASES);
const LOG = [];
for (const name of names) {
  const { options = {}, files, steps } = CASES[name];
  const root = path.join(SCRATCH, name);
  const write = (texts) => {
    for (const [file, text] of Object.entries(texts)) {
      fs.mkdirSync(path.dirname(path.join(root, file)), { recursive: true });
      fs.writeFileSync(path.join(root, file), text);
    }
  };
  const read = () => {
    const all = fs.readdirSync(root, { recursive: true, withFileTypes: true }).filter((it) => it.isFile());
    const found = all.map((it) => path.relative(root, path.join(it.parentPath, it.name))).filter((it) => !it.startsWith(".git/"));
    return Object.fromEntries(found.sort().map((file) => [file, fs.readFileSync(path.join(root, file), "utf8")]));
  };
  fs.mkdirSync(path.join(root, ".git"), { recursive: true });
  write(files);
  const identity = options.identity ?? "local:/w";
  const workingDirectory = path.join(root, options.cwd ?? ".");
  const explicit = options.explicit ? path.join(root, options.explicit) : undefined;
  const snapshot = async () => {
    const { sources } = await readWorkspaceHookProjectSources({ workingDirectory, ...(explicit ? { explicitProjectConfigPath: explicit } : {}) });
    return buildWorkspaceHookBundleSnapshot({ workspaceIdentity: identity, workspacePath: workingDirectory, sources, runtimeRoot });
  };
  const reviewed = await snapshot();
  const commits = [];
  const running = [];
  let release;
  const held = new Promise((resolve) => { release = resolve; });
  let isHeld;
  const holding = new Promise((resolve) => { isHeld = resolve; });
  const start = (step) => {
    const port = createWorkspaceHookReviewMutationPort({ workingDirectory, workspaceIdentity: identity, ...(explicit ? { projectConfigPath: explicit } : {}), runtimeRoot });
    const reviewItemId = typeof step.item === "number" ? reviewed.hooks[step.item].reviewItemId : step.item;
    const running = port.toggle({ snapshot: { ...reviewed, workspaceIdentity: step.identity ?? identity }, reviewItemId, enabled: step.enabled }, async () => {
      commits.push(read());
      const act = step.commit ?? {};
      if (act.held) {
        isHeld();
        await held;
      }
      if (act.writes) write(act.writes);
      if (act.fails) throw new Error(act.fails);
    });
    return running.then((value) => ({ value }), (error) => ({ error }));
  };
  for (const step of steps) {
    if (step.do === "toggle") {
      running.push(start(step));
      if (step.background) await holding;
      else await running.at(-1);
    } else if (step.do === "release") release();
    else if (step.do === "write") write(step.files);
    else if (step.do === "readOnly") fs.chmodSync(path.join(root, step.name), step.on ? 0o555 : 0o755);
    else throw new Error(`no step ${step.do}`);
  }
  const present = await snapshot();
  const masked = (text) => {
    let out = text.replaceAll(root, "SCRATCH").replace(/config\.json\.[^' ]*\.tmp|\.config\.json[^' ]*\.tmp/g, ".tmp");
    if (reviewed) out = out.replaceAll(reviewed.bundleDigest.slice(0, 12), "<reviewed>");
    if (present) out = out.replaceAll(present.bundleDigest.slice(0, 12), "<present>");
    return out;
  };
  const answers = (await Promise.all(running)).map(({ value, error }) => {
    if (error) return { throws: { name: error.name, code: error.code, message: masked(error.message), cause: error.cause !== undefined } };
    const hooks = value.hooks.map(({ command, declarationEnabled, configuredEnabled, editable }) => ({ command, declarationEnabled, configuredEnabled, editable }));
    return { changed: value.bundleDigest !== reviewed.bundleDigest, hooks };
  });
  LOG.push(JSON.stringify({ case: name, node: process.version, options, files, steps, answers, commits, after: read() }));
}
if (LOG.some((line) => /[^\x20-\x7e]/.test(line))) throw new Error("a character that is not ASCII");
if (LOG.some((line) => line.includes(ROOT) || line.includes(process.env.HOME))) throw new Error("a path of this machine");
if (only.length) {
  for (const line of LOG) {
    const row = JSON.parse(line);
    console.log(row.case, JSON.stringify(row.answers), "commits", row.commits.length, "files", Object.keys(row.after).join(" "));
  }
} else {
  fs.writeFileSync(OUT, `${LOG.join("\n")}\n`);
  console.log(`${LOG.length} rows`);
}
