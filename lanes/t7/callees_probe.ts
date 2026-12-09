// mcp/image-normalization.ts hasOfficialCuaFrameAuthority; result-display.ts createMcpToolDisplay
// and createToolResultDisplay with options.
// Run from lanes/t7/scratch: ../../../x js /path/to/polybius-dev/Rust-Port/lanes/t7/callees_probe.ts
const C = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const img = await import(`${C}/core/src/mcp/image-normalization.ts`);
const rd = await import(`${C}/core/src/tool/executor/result-display.ts`);
const show = (label: string, value: unknown) => console.log(`${label}\t${JSON.stringify(value ?? null)}`);

const key = "zcode.cua/official-frame-integrity-v1";
const two = [{ type: "image" }, { type: "text", text: "x" }];
const auth: [string, unknown][] = [
  ["null", null], ["array", []], ["nocontent", { _meta: { [key]: true } }],
  ["nometa", { content: two }], ["falsymeta", { _meta: { [key]: 0 }, content: two }],
  ["plaintext", { _meta: { [key]: true }, content: [{ type: "image" }, { type: "text", text: "hello" }] }],
  ["noimage", { _meta: { [key]: true }, content: [{ type: "text", text: "hello" }] }],
];
for (const [label, value] of auth) show(`authority-${label}`, img.hasOfficialCuaFrameAuthority(value));

const mcp = { serverName: "  srv  ", toolName: "tool", description: "Does things" };
show("mcp-plain", rd.createMcpToolDisplay(mcp));
show("mcp-none", rd.createMcpToolDisplay(undefined));
show("mcp-blank", rd.createMcpToolDisplay({ serverName: " ", toolName: "t" }));
const ui = { ...mcp, pluginId: "plug", ui: { resourceUri: "ui://x/y", prefersBorder: false, showInline: true } };
show("mcp-ui", rd.createMcpToolDisplay(ui, { structuredContent: { a: 1 }, content: [{ type: "text", text: "hi" }], isError: true }));
show("display-mcp", rd.createToolResultDisplay("mcp__srv__tool", { content: [] }, { mcp }));
show("display-cua", rd.createToolResultDisplay("mcp__computer-use__Click", {
  content: [{ type: "text", text: "done" }, { type: "image", mimeType: "image/png", data: "QUJD" }],
  structuredContent: { error: { code: "E1", suggested_action: "retry" } }, isError: true,
}, { officialCua: false }));
show("display-node", rd.createToolResultDisplay("js", { images: [{ mimeType: "image/png", base64: "data:image/png;base64,QUJD" }, { mimeType: "text/plain", data: "x" }] }));
show("display-respond", rd.createToolResultDisplay("RespondToCoordinator", { status: "sent" }));
show("display-other", rd.createToolResultDisplay("Read", { text: "x" }));
