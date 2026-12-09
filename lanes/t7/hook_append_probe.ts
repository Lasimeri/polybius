// result-serialization.ts appendHookAdditionalContexts: string fit, truncation, structured blocks.
// Run from lanes/t7/scratch: ../../../x js /path/to/polybius-dev/Rust-Port/lanes/t7/hook_append_probe.ts
const C = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const rs = await import(`${C}/core/src/tool/executor/result-serialization.ts`);
const show = (label: string, value: unknown) => console.log(`${label}\t${JSON.stringify(value ?? null)}`);
const entry = (max: number) => ({ metadata: { name: "T" }, resultBudget: { maxInlineBytes: max, maxModelBytes: max, strategy: "truncate", preview: { direction: "head" } } });
const base = { content: "hello world", modelContent: "hello world", originalBytes: 11, returnedBytes: 11, truncated: false, budgetStrategy: "truncate" };
show("none", rs.appendHookAdditionalContexts(base, [], entry(1000)));
show("fits", rs.appendHookAdditionalContexts(base, ["ctx one"], entry(1000)));
show("cut", rs.appendHookAdditionalContexts(base, ["ctx one"], entry(40)));
const blocks = { ...base, modelContent: [{ type: "text", text: "hello world" }, { type: "image", dataUrl: "data:image/png;base64,QQ==", mediaType: "image/png" }] };
show("blocks", rs.appendHookAdditionalContexts(blocks, ["ctx"], entry(1000)));
show("blockscut", rs.appendHookAdditionalContexts(blocks, ["ctx"], entry(38)));
