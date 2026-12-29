// Rows of the original for project-storage/remote-policy.ts: two pure checks, called directly.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/remote_policy_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/remote_policy_probe.mjs record
//
// Every path is an invented text; none is opened. A member that a row does not hold was undefined.
// A row of the kind `roots` is one call of assertRemoteProjectRoots: `owner`, `roots`, `previous`.
// A row of the kind `task` is one call of assertRemoteTaskDirectories: `owner`, `project` (null is
// null), `path`, `further`. `error` is null where the call returned, else the text of the error.
// `group` says why a row was taken: `product` (everything against everything, two faults at once
// among them), `text` (two paths that differ as texts), `ignored` (a member no check looks at).
import { existsSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

await import("../t23/node_ts_hooks.mjs");
const SERVICES = "/path/to/polybius-dev/ref/ZCodium-build/packages/services/src";
const original = await import(`${SERVICES}/project-storage/remote-policy.ts`);

const APP = "/srv/work/app";
const OTHER = "/srv/work/other";
const REMOTE = "remote:docker:box";
const OWNERS = [undefined, "", "local", "Local", "LOCAL", " local", "local ", " ", "remote", REMOTE];
const TEXTS = [
  APP,
  "/srv/work/app/",
  "/srv/work/App",
  "/srv/work/app/sub",
  "/srv/work",
  "/srv/work/./app",
  "/srv/work//app",
  "/srv/work/app ",
  "",
  "/srv/work/\u00e9",
  "/srv/work/e\u0301",
];

const project = (paths, more = {}) => ({
  id: "project-1",
  hostId: REMOTE,
  name: "name",
  nameOverridden: false,
  roots: paths.map((rootPath, position) => ({ rootPath, position, isPrimary: position === 0 })),
  position: 0,
  pinned: false,
  deleted: false,
  createdAt: 100,
  updatedAt: 100,
  ...more,
});
const frozen = (value) => {
  if (value !== null && typeof value === "object") Object.values(Object.freeze(value)).forEach(frozen);
  return value;
};

const answer = (call) => {
  try {
    const value = call();
    if (value !== undefined) throw new TypeError("the probe: a value was answered");
    return null;
  } catch (thrown) {
    if (thrown.constructor !== Error) throw thrown;
    return thrown.message;
  }
};
const rootsRow = (group, owner, roots, previous) => {
  frozen([roots, previous]);
  const error = answer(() => original.assertRemoteProjectRoots(owner, roots, previous));
  return { kind: "roots", group, owner, roots, previous, error };
};
const taskRow = (group, owner, held, path, further) => {
  frozen([held, further]);
  const error = answer(() => original.assertRemoteTaskDirectories(owner, held, path, further));
  return { kind: "task", group, owner, project: held, path, further, error };
};

const small = () => [
  rootsRow("product", REMOTE, [APP], undefined),
  rootsRow("product", REMOTE, [], project([OTHER])),
  rootsRow("product", REMOTE, [APP], project([OTHER])),
  rootsRow("product", "local", [], project([OTHER])),
  taskRow("product", REMOTE, project([APP]), APP, []),
  taskRow("product", REMOTE, null, OTHER, [OTHER]),
  taskRow("product", REMOTE, project([APP]), OTHER, [OTHER]),
  taskRow("product", REMOTE, project([APP]), OTHER, undefined),
];

const rest = () => {
  const rows = [];
  for (const owner of OWNERS) {
    for (const roots of [[], [APP], [OTHER], [APP, APP], [APP, OTHER]])
      for (const previous of [undefined, [], [APP], [OTHER], [APP, APP], [APP, OTHER], [OTHER, APP]])
        rows.push(rootsRow("product", owner, roots, previous && project(previous)));
    for (const held of [undefined, null, [], [APP], [OTHER], [APP, APP], [APP, OTHER], [OTHER, APP]])
      for (const path of [APP, OTHER, ""])
        for (const further of [undefined, [], [APP], [OTHER], [""], [OTHER, APP]])
          rows.push(taskRow("product", owner, held && project(held), path, further));
  }
  for (const one of TEXTS)
    for (const two of TEXTS) {
      rows.push(rootsRow("text", REMOTE, [one], project([two])));
      rows.push(taskRow("text", REMOTE, project([one]), two, []));
    }
  const second = [{ rootPath: APP, position: 7, isPrimary: false }];
  for (const more of [{ hostId: "local" }, { hostId: "" }, { deleted: true }, { legacySingleRoot: true }, { directoryMatchPath: OTHER }, { primaryRootStatus: "missing" }, { roots: second }])
    for (const path of [APP, OTHER]) {
      rows.push(rootsRow("ignored", REMOTE, [path], project([APP], more)));
      rows.push(taskRow("ignored", REMOTE, project([APP], more), path, []));
    }
  return rows;
};

const mode = process.argv[2];
if (mode === "small") {
  for (const row of small()) console.log(row.kind, Object.keys(row).join(","), "error", row.error);
} else if (mode === "record") {
  const cases = rest();
  const count = (kind, group) => cases.filter((row) => row.kind === kind && row.group === group).length;
  const counts = Object.fromEntries(["roots", "task"].map((kind) => [kind, Object.fromEntries(["product", "text", "ignored"].map((group) => [group, count(kind, group)]))]));
  const rows = [{ kind: "meta", node: process.version, counts }, ...cases];
  const out = fileURLToPath(new URL("./remote_policy_probe.out", import.meta.url));
  const escaped = (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`;
  const lines = rows.map((row) => JSON.stringify(row).replace(/[^ -~]/g, escaped));
  const text = lines.map((line) => `${line}\n`).join("");
  if (existsSync(out) || /[^\n -~]/.test(text) || new Set(lines).size !== lines.length || /home|NVMe/i.test(text)) {
    console.log("REFUSED: the record stands, a character outside ASCII, a row twice, or a place of the machine");
    process.exit(1);
  }
  writeFileSync(out, text);
  console.log("rows", rows.length, "counts", JSON.stringify(counts), "bytes", text.length);
}
