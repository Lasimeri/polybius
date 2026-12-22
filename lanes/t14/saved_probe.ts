// Probe (lane t14, run 2): pins the expected values of the saved_workflows tests.
// Run from lanes/t14/scratch: HOME=$PWD ../../../x js /path/to/polybius-dev/Rust-Port/lanes/t14/saved_probe.ts
const H = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/src/tool/handlers/saved-workflows";
const f = await import(`${H}/frontmatter.ts`);
const a = await import(`${H}/args.ts`);
const s = await import(`${H}/store.ts`);
const show = (label: string, value: unknown) => console.log(`${label}\t${JSON.stringify(value ?? null)}`);

const meta = { description: "Review a PR", whenToUse: "on review", args: { pr: { type: "string", required: true }, n: { type: "number", default: 3 } } };
const text = f.serializeSavedWorkflow(meta, "await agent(\"x\");\n");
show("serialized", text);
show("parsed", f.parseSavedWorkflow("\n" + text));
show("missing", f.parseSavedWorkflow("const x = 1;"));
show("unterminated", f.parseSavedWorkflow("/* zcode-workflow\ndescription: x\n"));
show("badYaml", f.parseSavedWorkflow("/* zcode-workflow\ndescription: [x\n*/\n"));
show("badMeta", f.parseSavedWorkflow("/* zcode-workflow\ndescriptio: x\n*/\n"));
show("emptyMeta", f.parseSavedWorkflow("/* zcode-workflow\n*/\n"));

show("argsOk", a.validateWorkflowArgs(meta.args, { pr: "12" }));
show("argsBad", a.validateWorkflowArgs(meta.args, { pr: 3, extra: true }));
show("argsNone", a.validateWorkflowArgs(undefined, { x: [1] }));
show("argsObj", a.validateWorkflowArgs({ b: { type: "boolean", default: null } }, undefined));

// `x js` runs from the repository root: every written path is under the lane's scratch.
const S = "/path/to/polybius-dev/Rust-Port/lanes/t14/scratch";
const cwd = `${S}/saved-proj`;
const home = `${S}/saved-home`;
const { mkdirSync, writeFileSync } = await import("node:fs");
mkdirSync(`${home}/.zcodium/workflows`, { recursive: true });
writeFileSync(`${home}/.zcodium/workflows/shared.dwf.ts`, text);
writeFileSync(`${home}/.zcodium/workflows/bad.dwf.ts`, "no block");
writeFileSync(`${home}/.zcodium/workflows/bad name.dwf.ts`, text);
show("save", s.saveSavedWorkflow({ cwd, name: "shared", meta, script: "1;\n", homeDir: home }));
const rel = (v: unknown) => JSON.parse(JSON.stringify(v).split(S).join("<S>"));
show("list", rel(s.listSavedWorkflows({ cwd, homeDir: home })));
show("listGlobal", rel(s.listSavedWorkflows({ cwd, scope: "global", homeDir: home })));
show("resolve", rel(s.resolveSavedWorkflow({ cwd, name: "shared", homeDir: home })));
show("resolveBad", rel(s.resolveSavedWorkflow({ cwd, name: "../x", homeDir: home })));
show("resolveNone", rel(s.resolveSavedWorkflow({ cwd, name: "nope", homeDir: home })));
show("shadow", s.findSavedWorkflowShadowing({ cwd, name: "shared", scope: "project", homeDir: home }));
show("move", rel(s.moveSavedWorkflow({ cwd, name: "shared", homeDir: home })));
