// Lane t23 run 2: the ORIGINAL's packages/services/src/paths.ts. One JSON array per line:
//   ["hash", [workspacePath, workspaceIdentity], hash]
//   ["snapshot" | "deleted", [workspacePath, taskId, workspaceIdentity], path under "<root>"]
//   ["windows", [target, env, appInstallDir], result]   validateDataBaseDirTarget, win32
// Run: ./x js lanes/t23/paths_probe.ts  (writes lanes/t23/paths_probe.out)
import { writeFileSync } from "node:fs";
const paths = await import("/path/to/polybius-dev/ref/ZCodium-build/packages/services/src/paths.ts");
const LOG: string[] = [];
const say = (row: unknown) => LOG.push(JSON.stringify(row));
const root = paths.getZCodeDataRootDir();
for (const input of [["/w/project"], ["/w/project", "ssh://host/w"], ["/w/project", "  "], ["/w/project", " id "], [""], ["/w/caf\u00e9/\ud83d\ude00"]] as [string, string?][])
  say(["hash", [input[0], input[1] ?? null], paths.getWorkspaceHash(...input)]);
for (const input of [["/w/project", "task1"], ["/w/project", "task1", "id"]] as [string, string, string?][]) {
  say(["snapshot", [input[0], input[1], input[2] ?? null], paths.getLegacyTaskSessionSnapshotPath(...input).replace(root, "<root>")]);
  say(["deleted", [input[0], input[1], input[2] ?? null], paths.getLegacyDeletedTaskSessionSnapshotPath(...input).replace(root, "<root>")]);
}
const env = { PROGRAMFILES: "C:\\Program Files", "ProgramFiles(x86)": "C:\\Program Files (x86)\\", LocalAppData: "D:\\u\\AppData\\Local" };
for (const [target, dir] of [
  ["C:\\Program Files\\ZCode", null], ["c:/program files/x/../zcode/data/", null], ["C:\\Program Files\\ZCodeX", null],
  ["C:\\Program Files (x86)\\ZCode\\d", null], ["D:\\u\\AppData\\Local\\Programs\\ZCode", null], ["D:\\data", null],
  ["E:\\app\\d", "E:\\app"], ["\\\\srv\\share\\app\\d", "\\\\srv\\share\\app\\"], ["C:\\", null], ["", null],
] as [string, string | null][]) say(["windows", [target, env, dir], paths.validateDataBaseDirTarget(target, { platform: "win32", env, appInstallDir: dir })]);
writeFileSync(`${process.cwd()}/lanes/t23/paths_probe.out`, LOG.join("\n") + "\n");
console.log(LOG.join("\n"));
