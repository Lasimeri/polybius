// Rows of the original for the second group of the services: git/config.ts,
// storage/domain/storageCatalog.ts and bots/config.ts.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/group_two_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/group_two_probe.mjs record
//
// Every path is invented. The environment of the `git-env` rows is set by this script after the
// machine's own was emptied, so no row holds a value of the machine.
import { existsSync, writeFileSync } from "node:fs";

await import("../t23/node_ts_hooks.mjs");
const SERVICES = "/path/to/polybius-dev/ref/ZCodium-build/packages/services/src";
const rows = [{ kind: "meta", node: process.version }];
const constants = (module) => Object.fromEntries(
  Object.entries(module).filter(([, value]) => typeof value !== "function"),
);

// git/config.ts
const git = await import(`${SERVICES}/git/config.ts`);
rows.push({ kind: "constants", file: "git/config.ts", values: constants(git) });
rows.push({ kind: "git-null-device", value: git.getGitNullDevicePath() });
const paths = [
  "", ".", "/", "./", "//", ".//", "..", "../a", "./a", "/a", "//a", ".//a", "a", "a/", "a//", "a/b", "a/b/",
  "a\\b", "\\a", ".\\a\\", "ab", "ab/c", "a/bc", "./a/b//", ".a", ".a/b", "/./a", "a b/c", "\\\\", "a/.", "\u00e9/x",
];
for (const path of paths) {
  rows.push({
    kind: "git-path",
    path,
    git: git.normalizeGitPath(path),
    workspace: git.normalizeWorkspaceInRepoPath(path),
  });
}
for (const path of paths) {
  for (const workspace of ["", ".", "/", "a", "a/", "./a", "a/b", "a\\b", ".a", "\u00e9", "ab"]) {
    rows.push({
      kind: "git-scope",
      path,
      workspace,
      inside: git.isPathInWorkspaceScope(path, workspace),
      relative: git.toWorkspaceRelativeGitPath(path, workspace),
    });
  }
}
const machine = { ...process.env };
const setEnvironment = (values) => {
  for (const name of Object.keys(process.env)) delete process.env[name];
  Object.assign(process.env, values);
};
const local = [
  "GIT_ALTERNATE_OBJECT_DIRECTORIES", "GIT_COMMON_DIR", "GIT_CONFIG", "GIT_CONFIG_COUNT",
  "GIT_CONFIG_PARAMETERS", "GIT_DIR", "GIT_GRAFT_FILE", "GIT_IMPLICIT_WORK_TREE", "GIT_INDEX_FILE",
  "GIT_INTERNAL_SUPER_PREFIX", "GIT_NAMESPACE", "GIT_OBJECT_DIRECTORY", "GIT_PREFIX",
  "GIT_REPLACE_REF_BASE", "GIT_SHALLOW_FILE", "GIT_WORK_TREE",
];
for (const env of [
  {},
  { PATH: "/x/bin", LANG: "xx", LC_ALL: "yy", TERM: "zz", PAGER: "p", GIT_PAGER: "q", GIT_OPTIONAL_LOCKS: "1" },
  Object.fromEntries(local.map((name) => [name, "v"])),
  { GIT_DIR: "", GIT_AUTHOR_NAME: "kept", GIT_SSH_COMMAND: "kept", GIT_CONFIG_GLOBAL: "kept", GIT_TRACE: "kept" },
]) {
  setEnvironment(env);
  rows.push({ kind: "git-env", env, result: { ...git.getGitCommandEnv() } });
}
for (const binary of [null, "", "  ", "/x/git", " /x/git\t", "git", "\u00a0/x/git\ufeff"]) {
  setEnvironment(binary === null ? {} : { ZCODE_GIT_BINARY: binary });
  rows.push({ kind: "git-binary", binary, candidates: git.getGitBinaryCandidates() });
}
setEnvironment(machine);

// storage/domain/storageCatalog.ts
const catalog = await import(`${SERVICES}/storage/domain/storageCatalog.ts`);
const { STORAGE_CATEGORY_IDS } = await import(`${SERVICES}/../../shared/src/storage.ts`);
const files = `v2/tasks-index.sqlite v2/tasks-index.sqlite-wal cli/db/db.sqlite cli/db/db.sqlite-shm
v2/sessions/abc/task.json v2/checkpoints/ws/a/pending/x.bin cli/artifacts/sess_1/call.json
cli/agents/sess_1/agent_1/transcript.jsonl cli/agents/sess_1/agent_1/output.txt
cli/agents/sess_1/agent_1/metadata.json cli/debug/model-io-sess_x.jsonl cli/rollout/model-io-sess_x.jsonl
v2/dev/stdio-traffic/abc/x.ndjson v2/acp-traffic-proxy/captures/t.ndjson v2/logs/2026-09-04.log
cli/log/zcode-2026-09-04.jsonl v2/crash/archive/x.dmp feedback/logs/a.zip feedback/attachments/a.png
computer-use/run/helper.exit.log backup/session-projects-1/v2/x cli/db/backup/db.pre-projects.1.sqlite
cli/db/db.sqlite.bak-agent-control cli/db/db.sqlite.backup-before-drop-shm v2/migrations/x/journal.json
v2/model-providers.json.bak v2/model-providers.v1.backup.json v2/setting.json.corrupt-2026
v2/setting.json.codex-perf-backup-1 v2/config.json.pre-provider-v1-abc.bak cli/config.json.bak-2026
export-log/zcode-logs-1/a.zip export-log-stage/stage-x/a cli/exec/sess_1/out.txt
cli/image-cache/sess_1/a.png cli/plugins/cache/m/x cli/plugins/data/x v2/coding-plan-cache.json
v2/bots-model-cache.v2.json tmp/paste-attachments/2026/a.txt agents/claude-code/bin/x
agents/code-reviewer.md lite/releases/3.6.0/x computer-use/dev/App.app/Contents/x
bundled-agents/opencode.tgz v2/setting.json v2/credentials.json v2/acp-config/codex/x cli/config.json
cli/memories/projects/x.md security/workspace-hook-trust-v1.json workspace/default/a.html AGENTS.md
agent/sessions/x.json .DS_Store unknown-dir/deep/file v2/logs/a.log cli/debug/x.jsonl
\\cli\\debug\\x.jsonl /v2/logs/x.log/ v2/setting.json.lock computer-use/run/.tokens
v2/dev/zcode-stdio-tap.json v2/crash/live/current.dmp v2/setting.json.corrupt-1 v2/crash/archive/x
/ // v2 v2/ agent agents cli tmp cache clipboard editor-icon/x git-checkpoint-index/a/b cli/pdf-cache
cli/agents cli/agents/s cli/agents/s/transcript.jsonl cli/agents/s/a/b/transcript.jsonl
cli/agents/s/a/transcript.jsonl.x cli/sessions/s v2/session-bindings/a v2/checkpoints v2/checkpoints/pending/x
v2/checkpoints/tmp/ v2/checkpoints/tmp/x v2/checkpoints/a/b/tmp/x/y v2/checkpoints/pending v2/a/b.sqlite
v2/x.sqlite-journal v2/.sqlite cli/db/db.sqlite.x cli/db/db.sqlite. cli/db/other.sqlite cli/db cli/db/backups/x/y
cli/config.json.bak cli/config.json.ba cli/config.json.bak/x v2/.bak v2/a.bak v2/a.bak.x v2/a.backup.json v2/setting.json.
v2/setting.json.backup v2/setting.json.xbackupy v2/setting.json.corrupt v2/config.json.pre- v2/config.json.pre-x
v2/bots-model-cache.json v2/bots-model-cachex.json v2/bots-model-cache/x.json computer-use/run/.log
computer-use/run/a/b.log computer-use/run v2/a.json v2/a/b.json agents/.md agents/a.md agents/a/b.md
agents/a.mdx AGENTS.mdx AGENTS.md/x agents.md v2/dev v2/devx/a v2/dev/a v2/acp-stream-diagnostics/x cli/log cli/logs/x logs/x
v2/perf/x/y backup v2/backup/a/b export-log export-logs/x feedback feedback/logs lite computer-use/x
cli/plugins v2/agent-config/a v2/bots-runtime-locks/a v2/bot-attachments/a/b v2/certs/a v2/acp-auth/a
v2/provider/a cli/models/a cli/memories cli/workflows/a security commands/a/b skills/a/SKILL.md workflows/a
mailbox/a server/a controller/a launcher/a dev-signing/a cua-helper-dev-identity/a perf-task-manifests/a
plugin-workspace/a projects/a v2/credentials.json/ a/.credentials.json a/.tokens/b setting.json x/setting.json.lockx
v2/crash/live v2/crash/livex v2/crash/live/a/b v2//logs/x v2/logs//x cli//agents ./v2/logs/x V2/logs/x`.split(/\s+/);
files.push("", "v2/a\nb.json", "v2/checkpoints/a\nb/tmp/x", "cli/log/\u00e9.jsonl/x", " v2/logs/x", "v2/a.json\n");
const contexts = [
  { rootId: "home", hasCustomDataBaseDir: false },
  { rootId: "home", hasCustomDataBaseDir: true },
  { rootId: "dataBaseDir", hasCustomDataBaseDir: true },
];
for (const path of files) {
  rows.push({
    kind: "storage-path",
    path,
    normalized: catalog.normalizeStorageRelativePath(path),
    protected: catalog.isProtectedStoragePath(path),
    classes: contexts.map((context) => {
      const { categoryId, entryKey } = catalog.classifyStoragePath(path, context);
      return [categoryId, entryKey];
    }),
  });
}
for (const id of STORAGE_CATEGORY_IDS) {
  rows.push({
    kind: "storage-category",
    id,
    cleanability: catalog.getStorageCategoryCleanability(id),
    scopes: catalog.getStorageCleanScopes(id),
  });
}

// bots/config.ts
const bots = await import(`${SERVICES}/bots/config.ts`);
rows.push({ kind: "constants", file: "bots/config.ts", values: constants(bots) });
rows.push({ kind: "bots-default", name: "config", value: bots.createDefaultBotsConfig() });
rows.push({ kind: "bots-default", name: "commands", value: bots.createDefaultBotCommands() });
rows.push({ kind: "bots-reply", provider: null, value: bots.getDefaultBotReplyGranularity() });
for (const provider of ["telegram", "webhook", "feishu", "lark", "weixin", "discord", "wecom", "astrbot"]) {
  rows.push({ kind: "bots-reply", provider, value: bots.getDefaultBotReplyGranularity(provider) });
}
for (const id of ["", "bot-1", "a:b"]) {
  rows.push({ kind: "bots-key", id, credential: bots.buildBotCredentialKey(id), webhook: bots.buildBotWebhookSecretKey(id) });
}
const answer = (run) => {
  try {
    return { value: run() ?? null };
  } catch (error) {
    return { throws: error.name };
  }
};
const off = {
  status: false, new: false, workspace: false, model: false, mode: false, thoughtLevel: false,
  sandboxMode: false, approvalPolicy: false, reply: false,
};
for (const input of [
  undefined, null, {}, { status: false }, off, { sandboxMode: true, approvalPolicy: true }, { cli: true },
  { status: null, mode: null, reply: null }, { extra: true, model: false }, { mode: false }, [], "text", 7,
  { status: 0, model: "yes", mode: "" },
]) {
  rows.push({ kind: "bots-commands", absent: input === undefined, input: input ?? null, ...answer(() => bots.normalizeBotCommandPolicy(input)) });
}
const selection = { providerId: "p", modelId: "m" };
for (const input of [
  undefined, null, {}, { modelSelection: selection }, { modelSelection: { ...selection, extra: 1 } },
  { modelSelection: { ...selection, options: { thoughtLevel: "high" } } },
  { modelSelection: { ...selection, options: { reasoningLevel: " high " } } },
  { modelSelection: { ...selection, options: {} } },
  { modelSelection: { providerId: "", modelId: "m" } }, { modelSelection: { providerId: "p" } },
  { modelSelection: { providerId: " p ", modelId: " m " } }, { modelSelection: null }, { modelSelection: "p/m" },
  { model: "p/m", thoughtLevel: "high" }, { cli: "glm", mode: "plan" },
  { mode: "", sandboxMode: "", approvalPolicy: "" }, { mode: "a", sandboxMode: "b", approvalPolicy: "c" },
  { mode: null, extra: 1 }, { approvalPolicy: "c", mode: "a", modelSelection: selection }, [], "text",
]) {
  rows.push({ kind: "bots-current", absent: input === undefined, input: input ?? null, ...answer(() => bots.normalizeBotCurrentOptions(input)) });
}
for (const input of [
  { provider: "glm" }, { provider: "glm", modelSelection: selection, mode: "plan" }, { provider: "glm", mode: "" },
  { provider: "glm", modelSelection: { providerId: "", modelId: "m" } },
  { provider: "glm", modelSelection: { providerId: " p ", modelId: "m" } },
]) {
  rows.push({ kind: "bots-draft", input, ...answer(() => bots.normalizeBotDraftOptions(input)) });
}

const escaped = (value) => JSON.stringify(value).replace(
  /[\u007f-\uffff]/g,
  (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`,
);
const kinds = {};
for (const { kind } of rows) kinds[kind] = (kinds[kind] ?? 0) + 1;
const text = `${rows.map(escaped).join("\n")}\n`;
if (process.argv[2] === "record") {
  const record = new URL("./group_two_probe.out", import.meta.url);
  if (existsSync(record)) throw new Error("the record stands and is not rewritten");
  writeFileSync(record, text);
} else {
  const show = (kind, pick) => console.log(kind, rows.filter((row) => row.kind === kind).map(pick).join(" ; "));
  show("constants", (row) => JSON.stringify(row.values));
  show("git-binary", (row) => JSON.stringify(row.candidates));
  show("bots-commands", (row) => row.throws ?? Object.keys(row.value).length);
  show("bots-current", (row) => row.throws ?? JSON.stringify(row.value));
  show("bots-draft", (row) => JSON.stringify(row.value));
  show("bots-reply", (row) => row.value);
}
console.log(`rows ${rows.length}, a machine path in a row: ${/\/media\/|\/home\//.test(text)}, ${JSON.stringify(kinds)}`);
