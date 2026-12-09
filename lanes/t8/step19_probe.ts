// Lane t8: output.ts.
// Run (working directory lanes/t8/scratch): ../../../x js <absolute path of this file>
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const O = await import(`${R}/core/src/output.ts`);
const out = (label: string, value: unknown) => console.log(`${label}\t${JSON.stringify(value)}`);
out("json", O.formatJson({ a: [1, { b: null }], c: `x${String.fromCodePoint(0xe9)}` }));
out("empty", O.formatJson([]));
out("colors", [O.color.bold("t", true), O.color.cyan("t", true), O.color.dim("t", true), O.color.green("t", true), O.color.red("t", true), O.color.red("t", false)]);
out("nocolor", O.supportsColor(process.stdout, true));
