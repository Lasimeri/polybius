// embedded-search/shell.ts, embedded-search/capability.ts, tool/model-contract.ts.
// Run from lanes/t7/scratch: ../../../x js /path/to/polybius-dev/Rust-Port/lanes/t7/small_callees_probe.ts
const C = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const shell = await import(`${C}/core/src/embedded-search/shell.ts`);
const cap = await import(`${C}/core/src/embedded-search/capability.ts`);
const mc = await import(`${C}/core/src/tool/model-contract.ts`);

const show = (label: string, value: unknown) => console.log(`${label}\t${JSON.stringify(value ?? null)}`);

show("prelude", shell.shouldInjectEmbeddedSearchBashPrelude());
for (const d of [undefined, "cmd", "posix", "git-bash", "legacy-shell"]) {
  show(`shell-${d}`, shell.supportsEmbeddedSearchShellSelection(d === undefined ? undefined : { dialect: d, source: "auto-detected" }));
}
for (const bash of [true, false]) {
  for (const en of [undefined, true, false]) {
    show(`cap-${bash}-${en}`, cap.resolveEmbeddedSearchBranchCapability({ bashAvailable: bash, embeddedSearchBranchEnabled: en }));
  }
}

const base = { metadata: { name: "T", description: "old", readOnly: true }, inputSchema: { type: "object" } };
const projections: Record<string, any> = {
  none: undefined,
  empty: {},
  desc: { description: "new" },
  emptyDesc: { description: "" },
  schema: { inputSchema: { type: "object", properties: { a: { type: "string" } } } },
  both: { description: "new", inputSchema: { type: "string" } },
};
for (const [k, p] of Object.entries(projections)) {
  const entry: any = { ...base, resolveModelContract: (ctx: any) => (ctx.supportsPdf ? p : undefined) };
  for (const pdf of [true, false]) {
    const r = mc.resolveToolEntryModelContract(entry, { supportsPdf: pdf });
    show(`entry-${k}-${pdf}`, { same: r === entry, description: r.metadata.description, inputSchema: r.inputSchema });
    const c = mc.projectToolModelContract({ name: "T", description: "cd", inputSchema: { type: "null" } }, entry, { supportsPdf: pdf });
    show(`contract-${k}-${pdf}`, c);
  }
}
show("contract-noentry", mc.projectToolModelContract({ name: "T", description: "cd", inputSchema: { type: "null" } }, undefined, { supportsPdf: true }));
show("entry-noresolver", mc.resolveToolEntryModelContract(base as any, { supportsPdf: true }) === base);
