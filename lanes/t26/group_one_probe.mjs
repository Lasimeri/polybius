// Rows of the original for the first group of the services: descriptors.ts,
// project-storage/contract.ts (shapes written by the original's own repository) and
// providers/api/apiJson.ts. node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/group_one_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/group_one_probe.mjs record
//
// A row holds no path of the machine (the project paths are invented), no real time (the clock is
// fixed) and no random id (project ids are written PROJECT-n and trace ids TRACE-n, in the order of
// the tree).
import { existsSync, mkdirSync, writeFileSync } from "node:fs";
import { DatabaseSync } from "node:sqlite";

await import("../t23/node_ts_hooks.mjs");
const BASE = "/path/to/polybius-dev";
const SERVICES = `${BASE}/ref/ZCodium-build/packages/services/src`;
const SCRATCH = `${BASE}/target/t26/probe-scratch/group_one`;
mkdirSync(SCRATCH, { recursive: true });
Date.now = () => 1700000000000;

const rows = [{ kind: "meta", node: process.version }];

const { createServiceDescriptor } = await import(`${SERVICES}/descriptors.ts`);
const { ServiceChannels } = await import(`${BASE}/ref/ZCodium-build/packages/shared/src/channels.ts`);
const members = new Set(Object.values(ServiceChannels));
for (const name of [ServiceChannels.Git, ServiceChannels.ZCodeAgent, "gen-ui", "no such channel", ""]) {
  const made = createServiceDescriptor(name);
  rows.push({
    kind: "descriptor",
    name,
    member: members.has(name),
    keys: Object.keys(made),
    channelName: made.channelName,
    brand: "_brand" in made,
  });
}

const { readApiJson } = await import(`${SERVICES}/providers/api/apiJson.ts`);
const URL_TEXT = "https://example.com/client/configs";
const cases = [
  // The two cases of packages/services/test/apiJson.test.ts.
  ["test: status 401 with an error text", 401, [], '{"error":"invalid token"}'],
  ["test: body is no JSON", 200, [], "not-json"],
  ["object", 200, [], '{"b":1,"a":[true,null,"x"]}'],
  ["created", 201, [], "[1,2.5]"],
  ["null body text", 200, [], "null"],
  ["blanks around the value", 200, [], ' \n{"a":1}\t'],
  ["byte order mark", 200, [], "\ufeff{\"a\":1}"],
  ["empty body", 200, [["x-request-id", "r-1"]], ""],
  ["cut off", 200, [["x-trace-id", " t-1 "], ["x-other", "no"]], '{"a":'],
  ["trailing text", 299, [], '{"a":1} x'],
  ["message", 500, [], '{"message":"broken"}'],
  ["msg", 500, [], '{"msg":"broken msg"}'],
  ["detail", 422, [], '{"detail":"broken detail"}'],
  ["error before message", 400, [], '{"message":"second","error":"first"}'],
  ["error is an object", 400, [], '{"error":{"message":"inner"},"message":"outer"}'],
  ["error is an object alone", 400, [], '{"error":{"message":"inner"}}'],
  ["error is empty, message is not", 400, [], '{"error":"","message":"outer"}'],
  ["error is blank", 400, [], '{"error":"  "}'],
  ["error has blanks", 400, [], '{"error":"  a b \\n"}'],
  ["error ends in U+00A0 and U+FEFF", 400, [], '{"error":"a\\u00a0\\ufeff"}'],
  ["error ends in U+0085", 400, [], '{"error":"a\\u0085"}'],
  ["plain text", 502, [], "  Bad Gateway \n"],
  ["plain text ends in U+FEFF", 502, [], "Bad\ufeff"],
  ["blank body", 503, [], " \n "],
  ["empty error body", 404, [], ""],
  ["JSON null", 400, [], "null"],
  ["JSON number", 400, [], " 12 "],
  ["JSON text", 400, [], '"text"'],
  ["JSON list", 400, [], '["error"]'],
  ["redirect status", 304, [], null],
  ["three headers", 500, [["x-span-id", "s"], ["x-trace-id", "t"], ["x-request-id", "r"]], "x"],
  ["blank header", 500, [["x-span-id", "  "], ["x-trace-id", ""]], "x"],
  ["method in small letters", 500, [], "x", "post"],
  ["method is empty", 500, [], "x", ""],
];
for (const [name, status, headers, body, method] of cases) {
  const seen = [];
  const client = {
    request: async (input, init) => {
      seen.push([String(input), init?.method ?? null]);
      return new Response(body, { status, headers });
    },
  };
  const row = { kind: "api", name, status, headers, body, method: method ?? null };
  try {
    row.value = await readApiJson(client, URL_TEXT, method === undefined ? undefined : { method });
  } catch (error) {
    row.error = {
      name: error.name,
      message: error.message,
      url: error.url,
      method: error.method,
      status: error.status,
      responseHeaders: error.responseHeaders ?? null,
      cause: error.cause === undefined ? null : String(error.cause),
    };
  }
  row.requests = seen;
  rows.push(row);
}
{
  const failure = new Error("no way out");
  const client = { request: async () => { throw failure; } };
  const thrown = await readApiJson(client, URL_TEXT).then(() => null, (error) => error);
  rows.push({ kind: "api-client-throws", same: thrown === failure });
}
for (const status of [200, 500]) {
  const client = {
    request: async () => new Response(new ReadableStream({
      pull(controller) { controller.error(new TypeError("terminated")); },
    }), { status }),
  };
  const thrown = await readApiJson(client, URL_TEXT).then(() => null, (error) => error);
  rows.push({ kind: "api-body-breaks", status, name: thrown.name, message: thrown.message });
}

const { projectStorage } = await import(`${SERVICES}/project-storage/index.ts`);
const db = new DatabaseSync(":memory:");
db.exec(`CREATE TABLE tasks (
  workspace_key TEXT, workspace_path TEXT, workspace_identity TEXT, task_id TEXT,
  title TEXT DEFAULT '', provider TEXT DEFAULT 'glm', title_overridden INTEGER DEFAULT 0,
  deleted INTEGER DEFAULT 0, archived INTEGER DEFAULT 0, pinned INTEGER DEFAULT 0,
  unread_at INTEGER, task_status TEXT DEFAULT 'completed', created_at INTEGER DEFAULT 1,
  updated_at INTEGER DEFAULT 2, PRIMARY KEY(workspace_key,task_id));
  CREATE TABLE task_groups(group_id TEXT PRIMARY KEY,title TEXT,color TEXT,created_at INTEGER,updated_at INTEGER);
  CREATE TABLE task_group_members(group_id TEXT,workspace_key TEXT,workspace_path TEXT,workspace_identity TEXT,task_id TEXT,sort_order INTEGER);
  CREATE TABLE task_group_workspace_bootstraps(workspace_key TEXT PRIMARY KEY,group_id TEXT);
  CREATE TABLE task_group_view_node_orders(node_type TEXT,node_key TEXT,sort_order INTEGER);
  CREATE TABLE automations(automation_id TEXT PRIMARY KEY,workspace_key TEXT,workspace_path TEXT);
  CREATE TABLE off_peak_tasks(off_peak_task_id TEXT PRIMARY KEY,workspace_key TEXT,workspace_path TEXT);`);
const add = (id, path, identity) => db
  .prepare("INSERT INTO tasks(workspace_key,workspace_path,workspace_identity,task_id,title) VALUES(?,?,?,?,?)")
  .run(identity ?? path, path, identity ?? null, id, `title ${id}`);
add("one", "/w/a");
add("two", "/w/b", "identity-b");
add("gone", "/w/a");
await projectStorage.migrate(db, {
  backupDirectories: [SCRATCH],
  now: () => 10,
  settings: { recentProjects: [], lastWorkspaceSession: [{ kind: "local", workspacePath: "/w/a" }] },
});
const repository = projectStorage.repository(db);
const saved = repository.saveProject({ name: "Named", roots: ["/w/c", "/w/d"], primaryRoot: "/w/d", pinned: true });
const reserved = repository.reserveCreatedTask({
  task: { workspacePath: "/w/d", taskId: "new" },
  projectId: saved.id,
  additionalDirectories: ["/w/c"],
});
const unclassified = repository.reserveCreatedTask({
  task: { workspacePath: "/w/z", workspaceIdentity: "identity-z", taskId: "loose" },
  projectId: null,
});
db.prepare("UPDATE tasks SET deleted=1 WHERE task_id='gone'").run();
const archived = repository.archiveInactive({ cutoff: 5, activeTasks: [{ workspacePath: "/w/a", taskId: "one" }] });
const tree = repository.readTree({ includeDeleted: true, includeDeletedTasks: true, includeTasks: true });
const bare = repository.readTree({ includeTasks: false });
const ids = new Map([...tree.projects, saved].map((project) => [project.id, 0]));
let count = 0;
for (const id of ids.keys()) ids.set(id, `PROJECT-${(count += 1)}`);
tree.tasks.forEach((task, index) => ids.set(task.traceId, `TRACE-${index + 1}`));
const masked = (value) => JSON.parse(
  [...ids].reduce((text, [id, name]) => text.replaceAll(id, name), JSON.stringify(value)),
);
rows.push({ kind: "shape", type: "VirtualProject", value: masked(saved) });
rows.push({ kind: "shape", type: "ProjectDirectories", value: masked(reserved) });
rows.push({ kind: "shape", type: "ProjectDirectories", value: masked(unclassified) });
rows.push({ kind: "shape", type: "ProjectTaskRef[]", value: masked(archived) });
rows.push({ kind: "shape", type: "ProjectTree", value: masked(tree) });
rows.push({ kind: "shape", type: "ProjectTree", value: masked(bare) });
db.close();

const escaped = (value) => JSON.stringify(value).replace(
  /[\u007f-\uffff]/g,
  (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`,
);
const text = `${rows.map(escaped).join("\n")}\n`;
const kinds = {};
for (const { kind } of rows) kinds[kind] = (kinds[kind] ?? 0) + 1;
if (process.argv[2] === "record") {
  const record = new URL("./group_one_probe.out", import.meta.url);
  if (existsSync(record)) throw new Error("the record stands and is not rewritten");
  writeFileSync(record, text);
}
console.log(`rows ${rows.length}, a machine path in a row: ${text.includes("/media/")}, ${JSON.stringify(kinds)}`);
console.log(`projects ${tree.projects.length}, tasks ${tree.tasks.length}, deleted ${tree.deletedTasks?.length}, archived ${archived.length}`);
if (process.argv[2] === "small") {
  console.log(`tree keys ${Object.keys(tree)}; project keys ${Object.keys(tree.projects[0] ?? {})}`);
  console.log(`task keys ${Object.keys(tree.tasks[0] ?? {})}; deleted keys ${Object.keys(tree.deletedTasks?.[0] ?? {})}`);
  console.log(`trace ids ${tree.tasks.map((task) => task.traceId)}; times ${saved.createdAt} ${saved.updatedAt}; host ${saved.hostId}`);
  console.log(`401:${rows.find((row) => row.status === 401)?.error?.message}; breaks: ${rows.filter((row) => row.kind === "api-body-breaks").map((row) => row.message).join(" | ")}`);
}
