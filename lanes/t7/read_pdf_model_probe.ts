// readPdfFile with `pages` under a session model whose inputFormat.supportsImage is false, true,
// and with no model; no FileSystemPort, so nothing is read or written.
// Run from lanes/t7/scratch: HOME=$PWD ../../../x js /path/to/polybius-dev/Rust-Port/lanes/t7/read_pdf_model_probe.ts
const C = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { readPdfFile } = await import(`${C}/core/src/tool/handlers/read-pdf.ts`);
const model = (supportsImage: boolean) => ({ properties: { inputFormat: { supportsImage, supportsPdf: true } } });
const base = { toolCallId: "c", traceId: "t" };
for (const [label, context] of [
  ["imageFalse", { ...base, model: model(false) }],
  ["imageTrue", { ...base, model: model(true) }],
  ["noModel", base],
] as const) {
  const result = await readPdfFile({ filePath: "a.pdf", pages: "1" }, context as never);
  console.log(`${label}\t${JSON.stringify(result)}`);
}
