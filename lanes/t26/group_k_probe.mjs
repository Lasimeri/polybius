// Rows of the original for three files of group K: session/sessionModeOptions.ts,
// session/tasksDatabase/controller-remote-schema-v4.ts (its database is in memory, always) and
// setting/normalizeSettingsPatch.ts.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/group_k_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/group_k_probe.mjs record
//
// A patch is a list of entries: [key, value], and [key] alone for a key that is there and undefined.
// Every name, path and address is invented; no row holds a fact of the machine.
import { createHash } from "node:crypto";
import { existsSync, writeFileSync } from "node:fs";
import { DatabaseSync } from "node:sqlite";

await import("../t23/node_ts_hooks.mjs");
const SERVICES = "/path/to/polybius-dev/ref/ZCodium-build/packages/services/src";
const rows = [{ kind: "meta", node: process.version }];

// session/sessionModeOptions.ts
const { resolveProviderModeIdFromConfigOptions } = await import(`${SERVICES}/session/sessionModeOptions.ts`);
const option = (category, type, values) => ({
  id: "o", name: "O", ...(category === undefined ? {} : { category }), type, currentValue: "c",
  ...(values === undefined ? {} : { options: values.map((value) => ({ value, name: "N" })) }),
});
const modes = (...values) => [option("mode", "select", values)];
const MODE_IDS = [
  "default", "yolo", "guarded", "plan", "edit", "acceptEdits", "auto", "dontAsk", "bypassPermissions", "autoEdit", "build",
  "read-only", "read_only", "auto_edit", "auto-edit", "accept_edits", "accept-edits", "full-auto", "full_auto", "agent",
  "agent-full-access", "agent_full_access", "full-access", "full_access", "unknown", "Plan", "",
];
const mode = (configOptions, modeId) => {
  const params = { configOptions, ...(modeId === undefined ? {} : { modeId }) };
  rows.push({ kind: "mode", ...params, answer: resolveProviderModeIdFromConfigOptions(params) ?? null });
};
for (const asked of MODE_IDS) {
  mode(modes(asked), asked);
  for (const offered of MODE_IDS) if (offered !== asked) mode(modes(offered), asked);
}
for (const modeId of [undefined, null, "", "  ", " plan ", "\ufeffplan\u00a0", "\u0085plan"]) mode(modes("read-only", "plan"), modeId);
for (const [configOptions, modeId] of [
  [[], "plan"],
  [[option("mode", "select", undefined)], "plan"],
  [[option("mode", "select", [])], "plan"],
  [[option("mode", "boolean", ["plan"])], "plan"],
  [[option("model", "select", ["plan"])], "plan"],
  [[option(undefined, "select", ["plan"])], "plan"],
  [[option("model", "select", ["plan"]), option("mode", "boolean", ["plan"]), option("mode", "select", ["read_only"])], "plan"],
  [[option("mode", "select", ["yolo"]), option("mode", "select", ["plan"])], "plan"],
  [modes("read_only", "read-only"), "plan"],
  [modes("read_only", "plan"), "plan"],
  [modes("read_only", "read-only"), "read-only"],
  [modes(" plan "), "plan"],
  [modes(" full-auto "), "yolo"],
  [modes("own", " own "), "own"],
  [modes(" own "), "own"],
]) mode(configOptions, modeId);

// session/tasksDatabase/controller-remote-schema-v4.ts; the checksum is that of
// session/tasksDatabase/migrations.ts, lines 142 and 168.
const { CONTROLLER_REMOTE_SCHEMA_SQL: sql } = await import(`${SERVICES}/session/tasksDatabase/controller-remote-schema-v4.ts`);
const db = new DatabaseSync(":memory:");
const master = () => db.prepare("SELECT type, name, tbl_name, sql FROM sqlite_master ORDER BY rowid").all()
  .map((row) => [row.type, row.name, row.tbl_name, row.sql]);
db.exec(sql);
const once = master();
db.exec(sql);
const twice = master();
db.close();
rows.push({
  kind: "controller-schema", sql, checksum: createHash("sha256").update(JSON.stringify([sql])).digest("hex"), once, twice,
});

// setting/normalizeSettingsPatch.ts
const { normalizeSettingsPatch } = await import(`${SERVICES}/setting/normalizeSettingsPatch.ts`);
const entries = (object) => Object.entries(object).map(([key, value]) => (value === undefined ? [key] : [key, value]));
const patch = (...given) => {
  const row = { kind: "patch", patch: given };
  const object = {};
  for (const [key, value] of given) object[key] = value;
  try {
    row.answer = entries(normalizeSettingsPatch(object));
  } catch (error) {
    row.error = { name: error.name, message: error.message };
  }
  rows.push(row);
};
patch();
patch(["recentProjects", ["/p"]], ["other"]);
for (const locale of [["locale", "en-US"], ["locale", ""], ["locale", null], ["locale", 1], ["locale"]]) {
  patch(locale);
  patch(locale, ["recentProjects", []]);
  for (const preference of [["localePreference", "system"], ["localePreference", null], ["localePreference"]]) {
    patch(locale, preference);
    patch(preference, locale);
  }
}
for (const key of [
  "terminalFontFamily", "httpProxy", "httpProxyNoProxy", "httpProxyCaCertPath", "zcodeEndpointOrigin", "providerFamilyDomain",
  "dynamicWorkflowMode",
]) {
  patch([key]);
  for (const value of ["", "  ", "a", " a b ", "\ufeffa\u00a0", "\ufeff", "\u0085", "\u0085a", null, 0, false, [" a "], { a: " b " }]) {
    patch([key, value]);
  }
  patch(["other", 1], [key, " "], ["last", " kept "]);
}
const shell = { mode: "shell", dialect: "git-bash", id: " i ", label: "\ufeffl ", path: " /own path " };
const without = (key) => Object.fromEntries(Object.entries(shell).filter(([name]) => name !== key));
patch(["integratedTerminalShell"]);
for (const value of [
  null, "auto", 1, [], {}, { mode: "auto" }, { mode: "auto", id: 1 }, { mode: "other", id: " i " }, { mode: null }, shell,
  { path: " p ", more: " kept ", ...without("path") }, { ...shell, id: "", label: " ", path: "" },
]) patch(["integratedTerminalShell", value]);
for (const key of ["id", "label", "path"]) {
  patch(["integratedTerminalShell", without(key)]);
  for (const value of [null, 1, true, [], {}]) patch(["integratedTerminalShell", { ...shell, [key]: value }]);
}
patch(["integratedTerminalShell", { mode: "shell" }]);
patch(["integratedTerminalShell", { mode: "shell", id: " i ", label: null, path: 1 }]);
patch(["locale", "zh-CN"], ["httpProxy", " "], ["integratedTerminalShell", { mode: "auto" }], ["terminalFontFamily", " F "], ["httpProxyNoProxy", " a,b "]);

const ascii = (value) => JSON.stringify(value).replace(
  /[\u007f-\uffff]/g,
  (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`,
);
const out = new URL("group_k_probe.out", import.meta.url);
if (process.argv[2] === "small") {
  const counts = {};
  for (const row of rows) counts[row.kind] = (counts[row.kind] ?? 0) + 1;
  console.log(JSON.stringify(counts));
  console.log(ascii(rows.find((it) => it.kind === "mode" && it.answer !== null)));
  for (const row of rows.filter((it) => it.kind === "patch" && (it.error || it.patch[0]?.[1]?.more))) console.log(ascii(row).slice(0, 300));
  const schema = rows.find((it) => it.kind === "controller-schema");
  console.log(schema.sql.length, schema.checksum, schema.once.length, JSON.stringify(schema.once) === JSON.stringify(schema.twice));
} else if (process.argv[2] === "record" && !existsSync(out)) {
  writeFileSync(out, `${rows.map(ascii).join("\n")}\n`);
  console.log(`${rows.length} rows`);
} else {
  console.log("nothing written: say small or record, and a record is written once");
}
