// Lane t23 run 5: the ORIGINAL's bootstrap/src/workspace-hook-trust-cli.ts. One JSON object per
// line: { case, config, user, calls: [{ op, input, result | error }] }.
//   config  the text of <workspace>/<project directory>/config.json (null: no file)
//   user    the text of the user configuration file; it names the trust store's directory
//   op      inspect | grant | revoke | corrupt (writes a text that is no store file)
// SCRATCH is the case's directory; the bundle digest is written BUNDLE (it depends on the
// moment of the discovery and on paths) and `BUNDLE` in an input means the current one.
// Every case has one directory under target/t23/probe-scratch/hook-trust, reused: a run starts
// with an empty store file.
// Run: HOME=<that directory>/home ./x js lanes/t23/hook_trust_probe.ts
//   (writes lanes/t23/hook_trust_probe.out)
import { mkdirSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";

const BASE = "/path/to/polybius-dev/target/t23/probe-scratch/hook-trust";
if (!homedir().startsWith(BASE)) throw new Error("start with HOME in the scratch directory");
const trust = await import(
  "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/bootstrap/src/workspace-hook-trust-cli.ts"
);
const PROJECT_DIR = "." + "zcode";

const command = (text: string, extra = {}) => ({ type: "command", command: text, ...extra });
const two = {
  hooks: {
    enabled: true,
    events: {
      PreToolUse: [{ matcher: "Bash", hooks: [command("echo one"), command("echo two", { enabled: false })] }],
      SessionStart: [{ hooks: [{ type: "process", command: "node", args: ["a.js", "b c"] }] }],
    },
  },
};
const INSPECT = { op: "inspect", input: {} };
type Call = { op: string; input: Record<string, unknown> };
const cases: [string, unknown, unknown, Call[]][] = [
  ["no-config", null, {}, [INSPECT, { op: "grant", input: { allCurrent: true, bundleDigest: "x" } }]],
  ["no-hooks", { model: "a/b" }, {}, [INSPECT]],
  ["empty-events", { hooks: { enabled: true } }, {}, [INSPECT]],
  ["pending", two, {}, [
    INSPECT,
    { op: "grant", input: {} },
    { op: "grant", input: { hookDeclarationDigests: [] } },
    { op: "grant", input: { hookDeclarationDigests: ["0".repeat(64)] } },
    { op: "grant", input: { hookDeclarationDigests: ["0".repeat(64)], allCurrent: true } },
    { op: "grant", input: { allCurrent: true } },
    { op: "grant", input: { allCurrent: true, bundleDigest: "0".repeat(64) } },
    { op: "grant", input: { hookDeclarationDigests: ["FIRST", "FIRST"], appVersion: "1.2.3" } },
    { op: "grant", input: { allCurrent: true, bundleDigest: "BUNDLE" } },
    { op: "inspect", input: { workspaceIdentity: "remote:other" } },
    { op: "inspect", input: { workspaceIdentity: "   " } },
    { op: "revoke", input: {} },
    { op: "revoke", input: { all: true, hookDeclarationDigests: ["FIRST"] } },
    { op: "revoke", input: { hookDeclarationDigests: ["FIRST"] } },
    { op: "revoke", input: { all: true } },
  ]],
  ["other-identity", two, {}, [
    { op: "grant", input: { workspaceIdentity: " remote:box ", allCurrent: true, bundleDigest: "BUNDLE" } },
    INSPECT,
  ]],
  ["root-disabled", { hooks: { ...two.hooks, enabled: false } }, {}, [INSPECT, { op: "grant", input: { allCurrent: true, bundleDigest: "BUNDLE" } }]],
  ["root-unset", { hooks: { events: two.hooks.events } }, {}, [INSPECT]],
  ["user-enables", { hooks: { events: two.hooks.events } }, { hooks: { enabled: true, timeoutMs: 5000 } }, [INSPECT]],
  ["user-hooks-invalid", two, { hooks: { enabled: "yes" } }, [INSPECT]],
  ["config-not-json", "{", {}, [INSPECT, { op: "revoke", input: { all: true } }]],
  ["corrupt-store", two, {}, [
    { op: "corrupt", input: {} }, INSPECT,
    { op: "corrupt", input: {} }, { op: "grant", input: { allCurrent: true, bundleDigest: "BUNDLE" } },
    INSPECT,
  ]],
];

const LOG: string[] = [];
let calls = 0;
for (const [name, config, user, list] of cases) {
  const dir = `${BASE}/${name}`;
  const workspacePath = `${dir}/workspace`;
  const store = `${dir}/store/security/workspace-hook-trust-v1.json`;
  mkdirSync(`${workspacePath}/${PROJECT_DIR}`, { recursive: true });
  mkdirSync(`${workspacePath}/.git`, { recursive: true });
  mkdirSync(`${dir}/store/security`, { recursive: true });
  const configText = config === null ? null : typeof config === "string" ? config : JSON.stringify(config);
  if (configText !== null) writeFileSync(`${workspacePath}/${PROJECT_DIR}/config.json`, configText);
  const userText = JSON.stringify({ storage: { dir: `${dir}/store` }, ...(user as object) });
  const userConfigPath = `${dir}/user.json`;
  writeFileSync(userConfigPath, userText);
  writeFileSync(store, JSON.stringify({ schemaVersion: 1, records: [] }));
  let digest = "";
  let first = "";
  const mask = (text: string) => {
    const plain = text.replaceAll(dir, "SCRATCH");
    return digest ? plain.replaceAll(digest, "BUNDLE") : plain;
  };
  const rows: unknown[] = [];
  for (const call of list) {
    calls += 1;
    if (call.op === "corrupt") {
      writeFileSync(store, "{ no store");
      rows.push(call);
      continue;
    }
    // The current digests, read without the store: a corrupt one would be moved aside.
    if (JSON.stringify(call.input).match(/BUNDLE|FIRST/)) {
      const elsewhere = `${dir}/other-user.json`;
      writeFileSync(elsewhere, JSON.stringify({ ...JSON.parse(userText), storage: { dir: `${dir}/other` } }));
      const now = await trust.inspectWorkspaceHookTrust({ workspacePath, userConfigPath: elsewhere, ...("workspaceIdentity" in call.input ? { workspaceIdentity: call.input.workspaceIdentity } : {}) });
      digest = now.bundleDigest ?? "";
      first = now.items[0]?.hookDeclarationDigest ?? "";
    }
    const input = JSON.parse(JSON.stringify(call.input).replaceAll("BUNDLE", digest).replaceAll("FIRST", first));
    const run = { inspect: trust.inspectWorkspaceHookTrust, grant: trust.grantWorkspaceHookTrust, revoke: trust.revokeWorkspaceHookTrustCli }[call.op]!;
    try {
      const result = await run({ workspacePath, userConfigPath, ...input });
      if (result.bundleDigest) digest = result.bundleDigest;
      rows.push({ ...call, result: JSON.parse(mask(JSON.stringify(result))) });
    } catch (error) {
      rows.push({ ...call, error: mask(error instanceof Error ? error.message : String(error)) });
    }
  }
  LOG.push(JSON.stringify({ case: name, config: configText, user: userText.replaceAll(dir, "SCRATCH"), calls: rows }));
}
writeFileSync(`${process.cwd()}/lanes/t23/hook_trust_probe.out`, LOG.join("\n") + "\n");
console.log(`${cases.length} cases, ${calls} calls`);
