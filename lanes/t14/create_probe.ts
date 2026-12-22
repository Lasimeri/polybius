// Pins the expected values of the t14 create family's tests.
// Run from lanes/t14/scratch: HOME=$PWD ../../../x js /path/to/polybius-dev/Rust-Port/lanes/t14/create_probe.ts
const C = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const H = `${C}/core/src/tool/handlers`;
const show = (label: string, value: unknown) => console.log(`${label}\t${JSON.stringify(value ?? null)}`);

const s = await import(`${H}/create-workflow-source.ts`);
show("vScript", s.validateCreateWorkflowSource({ script: "s" }));
show("vTwo", s.validateCreateWorkflowSource({ script: "s", path: "p" }));
show("vArgs", s.validateCreateWorkflowSource({ script: "s", args: {} }));
show("n37", s.normalizeWorkflowMaxConcurrency(3.7));
show("n0", s.normalizeWorkflowMaxConcurrency(0));
// describeArgsDeclaration is module-private: observed through a path source with a bad argument.
const dir = `/path/to/polybius-dev/Rust-Port/lanes/t14/scratch/create-${Date.now()}`;
await (await import("node:fs/promises")).mkdir(dir, { recursive: true });
await Bun.write(`${dir}/w.dwf.ts`, "/* zcode-workflow\n{\"description\":\"d\",\"args\":{\"repo\":{\"type\":\"string\",\"required\":true,\"description\":\"the repo\"},\"n\":{\"type\":\"number\",\"default\":3}}}\n*/\nexport default 1;\n");
show("pathBadArgs", await s.resolveCreateWorkflowInput({ path: "w.dwf.ts", args: { n: "x" } }, dir));
show("noCatalog", await s.resolveCreateWorkflowInput({ script: "s", subagent_model: "m" }, dir));
