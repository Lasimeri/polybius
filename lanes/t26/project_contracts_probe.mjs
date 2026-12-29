// Rows of the original for remote-projects/contract.ts, project/contract.ts and setting/setting.ts.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/project_contracts_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/project_contracts_probe.mjs record
//
// `descriptor`: the channel name of a file's service descriptor. `reexport`: the one value that
// project/contract.ts hands on. `directory`: what the original's own service over a base in memory
// answers to `readDirectory`, as it goes over the wire. `difference`: such an answer with a legacy
// workspace that holds a member no type knows. Nothing is connected: the states of the connections
// are handed in. A random id is written as uuid-N, by its first appearance in a row.
import { existsSync, mkdirSync, writeFileSync } from "node:fs";
import { DatabaseSync } from "node:sqlite";
import { fileURLToPath } from "node:url";

await import("../t23/node_ts_hooks.mjs");
const out = fileURLToPath(new URL("./project_contracts_probe.out", import.meta.url));
const taken = existsSync(out);
const services = new URL("../../../ref/ZCodium-build/packages/services/src/", import.meta.url);
const load = (path) => import(new URL(path, services).href);
const scratch = fileURLToPath(new URL("../../../target/t26/probe-scratch/project-contracts", import.meta.url));
mkdirSync(scratch, { recursive: true });

const rows = [{ kind: "meta", node: process.version }];
for (const [file, name] of [
  ["remote-projects/contract.ts", "IRemoteProjectService"],
  ["project/contract.ts", "IProjectService"],
  ["setting/setting.ts", "ISettingService"],
]) {
  const loaded = await load(file);
  rows.push({ kind: "descriptor", file, name, values: Object.keys(loaded), descriptor: loaded[name] });
}
const { LEGACY_SINGLE_ROOT_PROJECT_PREFIX } = await load("project/contract.ts");
rows.push({ kind: "reexport", file: "project/contract.ts", value: LEGACY_SINGLE_ROOT_PROJECT_PREFIX });

const { projectStorage } = await load("project-storage/index.ts");
const { createRemoteProjectService } = await load("remote-projects/index.ts");
const base = async () => {
  const db = new DatabaseSync(":memory:");
  db.exec("PRAGMA foreign_keys=ON");
  await projectStorage.migrate(db, { backupDirectories: [scratch] });
  return db;
};
const masked = (value) => {
  const seen = [];
  return JSON.parse(JSON.stringify(value).replace(/[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}/g, (id) => {
    if (!seen.includes(id)) seen.push(id);
    return `uuid-${seen.indexOf(id) + 1}`;
  }));
};
const targets = {
  "ssh-short": { kind: "ssh", host: "ssh.example.test", username: "someone" },
  "ssh-long": {
    kind: "ssh",
    host: "ssh.example.test",
    username: "someone",
    port: 2222,
    sshConfigAlias: "alias",
    privateKeyPath: "/keys/one",
    passwordCredentialKey: "credential-name-one",
    privateKeyPassphraseCredentialKey: "credential-name-two",
    resourcePackages: { selectedPackageIds: ["package-one"] },
  },
  "wsl-short": { kind: "wsl" },
  "wsl-long": { kind: "wsl", distro: "distro", user: "someone" },
  docker: { kind: "docker", container: "container" },
  "server-short": { kind: "server", url: "https://server.example.test/" },
  "server-long": {
    kind: "server",
    url: "https://server.example.test/",
    name: "Server",
    workspacePath: "/work",
    serverId: "server-id",
    tokenCredentialKey: "credential-name-three",
  },
};
const states = new Map([
  ["ssh-short", { connectionStatus: "online", lastConnectionStatus: "connected" }],
  ["ssh-long", { connectionStatus: "connecting" }],
  ["docker", { connectionStatus: "offline", lastConnectionStatus: "failed", lastConnectionError: "refused" }],
  ["server-short", { connectionStatus: "offline", upgradeTarget: "controller", lastConnectionStatus: "needs-upgrade" }],
  ["server-long", { connectionStatus: "offline", upgradeTarget: "server", lastConnectionStatus: "needs-upgrade" }],
]);
const legacy = {
  kind: "remote",
  workspacePath: "/old",
  workspacePurpose: "project",
  workspaceIdentity: "ssh:ssh.example.test:/old",
  target: targets["ssh-short"],
  lastOpenedAt: 7,
  lastConnectionStatus: "failed",
  lastConnectionError: "refused",
};
const addLegacy = (db, id, workspace, position) =>
  db
    .prepare("INSERT INTO remote_project_entries(entry_id,host_id,cached_name,cached_roots_json,legacy_workspace_json,initial_position) VALUES(?,?,?,?,?,?)")
    .run(id, "ssh-short", "Old", "[]", JSON.stringify(workspace), position);

const directory = async (name, kind, options, prepare) => {
  const db = await base();
  const service = createRemoteProjectService({ database: async () => db, now: () => 100, ...options });
  await prepare(service, db);
  const answer = await service.readDirectory();
  rows.push({ kind, name, directory: masked(answer) });
  db.close();
};
const saveAll = async (service) => {
  for (const [id, target] of Object.entries(targets)) await service.saveHost({ id, target });
};
await directory("empty", "directory", {}, async () => {});
await directory("no-controller", "directory", { controller: false }, async () => {});
await directory("hosts", "directory", {}, saveAll);
await directory("hosts-with-states", "directory", { readConnectionStates: async () => states }, saveAll);
await directory("hosts-with-saved-facts", "directory", {}, async (service, db) => {
  await saveAll(service);
  db.prepare("UPDATE hosts SET last_connection_status='failed',last_connection_error='refused',last_opened_at=9 WHERE host_id='docker'").run();
});
await directory("entries", "directory", {}, async (service, db) => {
  await saveAll(service);
  await service.addEntry({
    hostId: "ssh-short",
    project: {
      projectId: "one",
      name: "One",
      roots: [
        { rootPath: "/one", position: 0, isPrimary: true },
        { rootPath: "/two", position: 1, isPrimary: false },
      ],
    },
  });
  await service.addEntry({ hostId: "docker", project: { projectId: "none", name: "No roots", roots: [] } });
  addLegacy(db, "legacy", legacy, 3);
});
await directory("legacy-with-an-unknown-member", "difference", {}, async (service, db) => {
  await saveAll(service);
  addLegacy(db, "legacy", { ...legacy, laterMember: "kept" }, null);
});

const ascii = (row) => JSON.stringify(row).replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`);
const lines = rows.map(ascii);
const leaks = lines.filter((line) => /1TB|home|\/media\//i.test(line)).length;
const summary = `rows ${rows.length}, leaks ${leaks}, longest ${Math.max(...lines.map(({ length }) => length))}`;
if (process.argv[2] === "small") {
  const facts = rows.map((row) => (row.directory ? `${row.kind} ${row.name}: hosts ${row.directory.hosts.length}, entries ${row.directory.entries.length}` : JSON.stringify(row)));
  console.log(facts.join("\n"));
  const entries = rows.find(({ name }) => name === "entries");
  console.log(JSON.stringify(entries.directory.entries));
  console.log(JSON.stringify(rows.find(({ name }) => name === "hosts-with-states").directory.hosts.at(-1)));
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
