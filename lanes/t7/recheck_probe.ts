// What the original's recheckPermissionHookModifiedInput answers for the glob entry under the
// default PermissionService and a few project rulesets.
// Run from lanes/t7/scratch: ../../../x js /path/to/polybius-dev/Rust-Port/lanes/t7/recheck_probe.ts
const C = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { recheckPermissionHookModifiedInput } = await import(`${C}/core/src/tool/executor/permission-input-recheck.ts`);
const { PermissionService } = await import(`${C}/core/src/permission/service.ts`);
const { globToolEntry } = await import(`${C}/core/src/tool/handlers/glob.ts`);

const show = (label: string, value: unknown) => console.log(`${label}\t${JSON.stringify(value ?? null)}`);
const deps: any = { permissionService: new PermissionService() };
const toolCall = { id: "c1", name: "glob", input: { pattern: "*.rs" } };
const context = { workingDirectory: "/ws", workspaceRoot: "/ws" };
const run = (label: string, mode: string, projectRules: unknown) =>
  show(label, recheckPermissionHookModifiedInput({
    deps, entry: globToolEntry, mode, modifiedInput: { pattern: "*.rs" }, projectRules, toolCall, context,
  } as any));
run("none build", "build", null);
run("none plan", "plan", null);
run("ask build", "build", { ask: [{ toolName: "glob" }] });
run("deny build", "build", { deny: [{ toolName: "glob" }] });
run("allow build", "build", { allow: [{ toolName: "glob" }] });
