// Rows of the original for six files of group E: skill-sync/skillSyncErrors.ts,
// skill-sync/skillSyncPath.ts, zcode-agent/automationToolPolicy.ts, zcode-agent/zcodeAgentErrors.ts,
// zcode-agent/zcodeAgentPresentationSurface.ts and zcode-agent/zcodeAgentSpawnCwd.ts.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/group_e_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/group_e_probe.mjs record
//
// Every path and name is invented; the working directory stands as /cwd, the scratch root under
// target/t26/probe-scratch as SCRATCH.
import { existsSync, mkdirSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

await import("../t23/node_ts_hooks.mjs");
const SERVICES = "/path/to/polybius-dev/ref/ZCodium-build/packages/services/src";
const rows = [{ kind: "meta", node: process.version }];
const CWD = process.cwd();

// skill-sync/skillSyncPath.ts
const attempt = (work) => {
  try {
    return { answer: work().replaceAll(CWD, "/cwd") };
  } catch (error) {
    return { error: error.message };
  }
};
const sync = await import(`${SERVICES}/skill-sync/skillSyncPath.ts`);
const PATHS = [
  "a", "a/b", "a/b/", "a/b//", "/a", "//a", "/", "", ".", "..", "a/..", "a/./b", "a//b", "../a", "a/../..", "a\\b", "\\a", "C:/a", "c:a", "C:", "1:/a",
  "...", "..a", "a/..b", " ", "a ", "a\nb", "\u00e9/\u4e2d", "a:b", "~/a", "SKILL.md", "a/b/c.txt",
];
for (const path of PATHS) {
  rows.push({ kind: "sync-normalize", path, ...attempt(() => sync.normalizeSkillSyncRelativePath(path)) });
  for (const root of ["/r/skill", "/r/skill/", "/", "rel/root", "", "/r/../s"]) {
    rows.push({ kind: "sync-within", root, path, ...attempt(() => sync.resolveSkillSyncPathWithin(root, path)) });
  }
}
for (const label of ["own label", ""]) {
  rows.push({ kind: "sync-normalize", path: "/a", label, ...attempt(() => sync.normalizeSkillSyncRelativePath("/a", { unsafePathLabel: label })) });
  rows.push({ kind: "sync-within", root: "/r", path: "..", label, ...attempt(() => sync.resolveSkillSyncPathWithin("/r", "..", { unsafePathLabel: label })) });
}

// skill-sync/skillSyncErrors.ts
const { createSkillSyncSizeLimitError } = await import(`${SERVICES}/skill-sync/skillSyncErrors.ts`);
for (const [actualBytes, maxBytes, phase] of [[11, 10, "selected-content"], [52428801, 52428800, "archive"], [9007199254740991, 0, "extracted-content"], [0, 0, "archive"]]) {
  const data = { actualBytes, maxBytes, phase };
  const error = createSkillSyncSizeLimitError(data);
  rows.push({ kind: "size-limit", data, name: error.name, code: error.code, message: error.message, text: String(error), same: error.data === data });
}

// zcode-agent/automationToolPolicy.ts; an absent list is a row without the member.
const policy = await import(`${SERVICES}/zcode-agent/automationToolPolicy.ts`);
rows.push({ kind: "tool-names", automation: policy.AUTOMATION_MUTATION_TOOL_NAMES, offPeak: policy.OFF_PEAK_MUTATION_TOOL_NAMES });
for (const current of [
  undefined, [], ["Bash"], ["CronDelete", "Bash"], ["Bash", "Bash", "CronCreate"], ["OffPeakCreate"], ["CronCreate", "CronUpdate", "CronDelete"], ["cronCreate", " CronCreate", ""], ["b", "a", "OffPeakCreate", "b"],
]) {
  rows.push({ kind: "denylist", name: "automation", current, answer: policy.mergeAutomationMutationToolDenylist(current) });
  rows.push({ kind: "denylist", name: "offPeak", current, answer: policy.mergeOffPeakMutationToolDenylist(current) });
}

// zcode-agent/zcodeAgentErrors.ts
const errors = await import(`${SERVICES}/zcode-agent/zcodeAgentErrors.ts`);
const code = errors.ZCODE_AGENT_MCP_STATUS_MODE_UNSUPPORTED_ERROR_CODE;
const unsupported = new errors.ZCodeAgentMcpStatusModeUnsupportedError();
rows.push({
  kind: "unsupported", constant: code, name: unsupported.name, code: unsupported.code, message: unsupported.message, text: String(unsupported),
  itself: errors.isZCodeAgentMcpStatusModeUnsupportedError(unsupported), absent: errors.isZCodeAgentMcpStatusModeUnsupportedError(undefined),
});
for (const value of [null, true, 1, "", code, {}, [], [code], { code }, { code, message: "m" }, { code: null }, { code: [code] }, { code: "OTHER" }, { code: code.toLowerCase() }, { code: `${code} ` }, { error: { code } }]) {
  rows.push({ kind: "is-unsupported", value, answer: errors.isZCodeAgentMcpStatusModeUnsupportedError(value) });
}

// zcode-agent/zcodeAgentPresentationSurface.ts; an absent fact is a row without the member.
const { resolveZCodeAgentPresentationSurface } = await import(`${SERVICES}/zcode-agent/zcodeAgentPresentationSurface.ts`);
for (const runtimeSurface of [undefined, "desktop_local_host", "remote_workspace_host"]) {
  for (const serviceAuthorityMode of [undefined, "desktop-local", "desktop-attached-remote", "standalone-server"]) {
    for (const desktopContextPromptEnabled of [undefined, true, false]) {
      const facts = { runtimeSurface, serviceAuthorityMode, desktopContextPromptEnabled };
      rows.push({ kind: "surface", facts, answer: resolveZCodeAgentPresentationSurface(facts) ?? null });
    }
  }
}

// zcode-agent/zcodeAgentSpawnCwd.ts: over a directory, a file, a path below the file and none.
const { resolveZCodeAgentSpawnCwd } = await import(`${SERVICES}/zcode-agent/zcodeAgentSpawnCwd.ts`);
const scratch = fileURLToPath(new URL("../../../target/t26/probe-scratch/spawn-cwd", import.meta.url));
mkdirSync(`${scratch}/dir`, { recursive: true });
mkdirSync(`${scratch}/other`, { recursive: true });
writeFileSync(`${scratch}/file`, "x");
const real = (path) => path?.replace("SCRATCH", scratch);
const masked = (answer) => ({ ...answer, cwd: answer.cwd.replace(scratch, "SCRATCH") });
for (const requestedCwd of ["SCRATCH/dir", "SCRATCH/file", "SCRATCH/file/child", "SCRATCH/none", ""]) {
  for (const workspacePath of [requestedCwd, "SCRATCH/dir/", "SCRATCH/none/"]) {
    for (const spawnFallbackCwd of [undefined, "", "SCRATCH/other", "SCRATCH/file", "SCRATCH/none"]) {
      const answer = await resolveZCodeAgentSpawnCwd({ requestedCwd: real(requestedCwd), workspacePath: real(workspacePath), spawnFallbackCwd: real(spawnFallbackCwd) });
      rows.push({ kind: "spawn-cwd", requestedCwd, workspacePath, spawnFallbackCwd, answer: masked(answer) });
    }
  }
}
// The probe handed in: what it answers for each path, and which paths it was asked for.
for (const requested of ["directory", "other", "denied"]) {
  for (const fallback of ["directory", "other", "denied"]) {
    const asked = [];
    const probe = async (path) => {
      asked.push(path);
      const answer = path === "/old" ? requested : fallback;
      if (answer === "denied") throw Object.assign(new Error("denied"), { code: "EACCES" });
      return { isDirectory: () => answer === "directory" };
    };
    const answer = await resolveZCodeAgentSpawnCwd({ requestedCwd: "/old", workspacePath: "/old", spawnFallbackCwd: "/fallback" }, probe);
    rows.push({ kind: "spawn-probe", requested, fallback, asked, answer });
  }
}

const KINDS = ["sync-normalize", "sync-within", "size-limit", "tool-names", "denylist", "unsupported", "is-unsupported", "surface", "spawn-cwd", "spawn-probe"];
const ascii = (row) => JSON.stringify(row).replace(/[^\x20-\x7e]/g, (it) => `\\u${it.charCodeAt(0).toString(16).padStart(4, "0")}`);
const out = new URL("./group_e_probe.out", import.meta.url);
if (process.argv[2] === "small") {
  for (const kind of KINDS) {
    const all = rows.filter((it) => it.kind === kind);
    console.log(all.length, ascii(all[Math.min(3, all.length - 1)]).slice(0, 500));
  }
  console.log("rows that name the machine:", rows.filter((it) => /home|media|NVMe/.test(JSON.stringify(it))).length);
} else if (process.argv[2] === "record" && !existsSync(out)) {
  writeFileSync(out, `${rows.map(ascii).join("\n")}\n`);
  console.log(`${rows.length} rows`);
} else {
  console.log("nothing written: say small or record, and a record is written once");
}
