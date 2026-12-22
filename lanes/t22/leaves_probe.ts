// What the original answers for the leaf files of mcp/: network.ts (prependRunningNodeDirectory),
// resource-subscriptions.ts, oauth-errors.ts (messages and classification).
// Run: ./x js lanes/t22/leaves_probe.ts
import { prependRunningNodeDirectory } from "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/adapters/src/mcp/network.ts";
import { McpResourceSubscriptionRegistry } from "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/adapters/src/mcp/resource-subscriptions.ts";
import {
  createInteractiveAuthorizationRequiredError,
  createTemporaryRefreshFailureError,
  classifyInteractiveAuthorizationTrigger,
} from "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/adapters/src/mcp/oauth-errors.ts";

const execs = new Set(["/opt/a/node", "/x/node"]);
const isExe = (p: string) => execs.has(p);
const rows: [string, Record<string, string>, string, string][] = [
  ["not node", { PATH: "/usr/bin" }, "/usr/bin/bun", "linux"],
  ["already there", { PATH: "/usr/bin:/n/bin" }, "/n/bin/node", "linux"],
  ["already there unnormalized", { PATH: "/usr/bin:/n/bin/" }, "/n/bin/node", "linux"],
  ["other node on path", { PATH: "/x:/usr/bin" }, "/n/bin/node", "linux"],
  ["prepend", { PATH: "/usr/bin" }, "/n/bin/node", "linux"],
  ["empty path", { HOME: "/h" }, "/n/bin/node", "linux"],
  ["lowercase key", { Path: "/usr/bin" }, "/n/bin/node", "linux"],
  ["empty entries", { PATH: "::/usr/bin:" }, "/n/bin/node", "linux"],
  ["upper NODE", { PATH: "/usr/bin" }, "/n/bin/NODE", "linux"],
  ["node.exe on linux", { PATH: "/usr/bin" }, "/n/bin/node.exe", "linux"],
];
for (const [name, env, execPath, platform] of rows) {
  const out = prependRunningNodeDirectory(env, { execPath, isExecutable: isExe, platform: platform as NodeJS.Platform });
  console.log(`network\t${name}\t${JSON.stringify(out)}`);
}

const r = new McpResourceSubscriptionRegistry();
const log = (op: string, v: unknown) => console.log(`subs\t${op}\t${JSON.stringify(v)}`);
log("add s1 u1 a", r.add("s1", "u1", "sess-a:1"));
log("add s1 u1 b", r.add("s1", "u1", "sess-b:1"));
log("add s1 u1 a again", r.add("s1", "u1", "sess-a:1"));
log("add s1 u2 a", r.add("s1", "u2", "sess-a:2"));
log("add s2 u1 b", r.add("s2", "u1", "sess-b:2"));
log("counts", r.counts());
log("subscribers s1 u1", r.subscribers("s1", "u1"));
log("all s1", r.allSubscribers("s1"));
log("uris s1", r.uris("s1"));
log("remove unknown", r.remove("s1", "u9", "x"));
log("remove s1 u1 b", r.remove("s1", "u1", "sess-b:1"));
log("remove s1 u1 b again", r.remove("s1", "u1", "sess-b:1"));
log("removeByPrefix sess-a", r.removeByPrefix("sess-a"));
log("counts after", r.counts());
log("remove s2 u1 b", r.remove("s2", "u1", "sess-b:2"));
log("counts end", r.counts());
log("uris none", r.uris("zz"));

const e1 = createInteractiveAuthorizationRequiredError({ reason: "invalid_grant", serverName: "srv", requiredScope: "a b", resourceMetadataUrl: "http://127.0.0.1/m" });
console.log(`err\tinteractive\t${JSON.stringify([e1.message, e1.code, e1.reason, e1.requiredScope, e1.resourceMetadataUrl])}`);
const e2 = createTemporaryRefreshFailureError({ serverName: "srv" });
console.log(`err\ttemporary\t${JSON.stringify([e2.message, e2.code])}`);
console.log(`err\tclassify interactive\t${JSON.stringify(classifyInteractiveAuthorizationTrigger(e1))}`);
console.log(`err\tclassify temporary\t${JSON.stringify(classifyInteractiveAuthorizationTrigger(e2) ?? null)}`);
console.log(`err\tclassify wrapped\t${JSON.stringify(classifyInteractiveAuthorizationTrigger(new Error("x", { cause: e1 })))}`);
console.log(`err\tclassify plain\t${JSON.stringify(classifyInteractiveAuthorizationTrigger(new Error("x")) ?? null)}`);
const e3 = createInteractiveAuthorizationRequiredError({ reason: "no_credentials", serverName: "srv", requiredScope: "" });
console.log(`err\tclassify empty scope\t${JSON.stringify(classifyInteractiveAuthorizationTrigger(e3))}`);
