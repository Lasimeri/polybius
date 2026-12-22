// handlers/node-repl-model-content.ts and the entry parts of node-repl.ts (no REPL is started).
// Run from lanes/t7/scratch: HOME=$PWD ../../../x js /path/to/polybius-dev/Rust-Port/lanes/t7/node_repl_probe.ts
const C = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const mc = await import(`${C}/core/src/tool/handlers/node-repl-model-content.ts`);
const nr = await import(`${C}/core/src/tool/handlers/node-repl.ts`);

const esc = (s: string) => s.replace(/[^\x20-\x7e]/gu, (c) => `\\u{${c.codePointAt(0)!.toString(16)}}`);
const show = (label: string, value: unknown) => console.log(`${label}\t${esc(JSON.stringify(value ?? null))}`);
const f = mc.formatJsModelContent;
show("empty", f({ logs: "" }));
show("logsResult", f({ logs: "a\nb", result: "42" }));
show("errHeader", f({ logs: "", error: { name: "TypeError", message: "x is\nnot", stack: "TypeError: x is\nnot\n    at a\n    at b  \n" } }));
show("errOther", f({ logs: "", error: { name: "E", message: "m", stack: "other first\n  at c\n" } }));
show("errNoStack", f({ logs: "", error: { name: "E", message: "m" } }));
show("errBlankFrames", f({ logs: "", error: { name: "E", message: "m", stack: "E: m\n   " } }));
show("shots", f({ logs: "", browserScreenshotPaths: ["/a.png", "/b.png"] }));
show("images", f({ logs: "l", images: [{ base64: "QUJD", mimeType: "image/png" }] }));
show("desc", nr.jsToolEntry.metadata.description);
show("descBrowserLen", nr.createJsToolEntry({ browserUseEnabled: true }).metadata.description.length);
show("descBrowserTail", nr.createJsToolEntry({ browserUseEnabled: true }).metadata.description.slice(-80));
