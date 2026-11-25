// Pins the digests of packages/shared/src/workspace-hook-digest.ts for
// crates/zc-shared/src/workspace_hook_digest.rs (`./x js lanes/q2/hook_digest_probe.ts`).
import { buildWorkspaceHookBundleSnapshot } from "/path/to/polybius-dev/ref/ZCodium-build/packages/shared/src/workspace-hook-digest.ts";

const snapshot = buildWorkspaceHookBundleSnapshot({
  workspaceIdentity: "id",
  workspacePath: "/w",
  discoveredAt: "2026-01-01T00:00:00.000Z",
  runtimeRoot: { enabled: true, timeoutMs: 60000, maxOutputBytes: 32768 },
  sources: [
    {
      canonicalPath: "/w/.zcode/config.json",
      baseDir: "/w",
      discoveryOrder: 0,
      configFileKind: ".zcode/config.json",
      explicitProjectConfig: false,
      editable: true,
      hooks: {
        timeoutMs: 1500,
        events: {
          PreToolUse: [
            {
              matcher: "Bash",
              hooks: [
                { type: "command", command: "echo hi", async: true, shell: true, statusMessage: "checking" },
                { type: "process", command: "node", args: ["a.js"], timeoutMs: 250 },
              ],
            },
          ],
          Stop: [{ hooks: [{ type: "command", command: "x", shell: "/bin/zsh", timeout: 2.5, enabled: false }] }],
        },
      },
    },
  ],
} as never);
console.log(JSON.stringify(snapshot!.hooks.map((h) => h.hookDeclarationDigest)));
console.log(snapshot!.bundleDigest);
console.log(JSON.stringify(snapshot!.hooks[0]));
console.log(JSON.stringify(snapshot!.hooks[2]));
