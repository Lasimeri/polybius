// bash-read-file-sources / bash-read-file-state / read-pdf helpers of the original.
// Run from lanes/t7/scratch: HOME=$PWD ../../../x js /path/to/polybius-dev/Rust-Port/lanes/t7/bash_read_probe.ts
const C = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const H = `${C}/core/src/tool/handlers`;
const out = (k: string, v: unknown) => console.log(`${k}\t${JSON.stringify(v)}`);

const src = await import(`${H}/bash-read-file-sources.ts`);
for (const command of ["cat a.txt", "head -n 5 a.txt", "tail -20 a.txt", "sed -n 3,7p a.txt",
  "sed -n 4p a.txt", "grep -n foo a.txt", "cat a.txt | head", "sed -i 3p a.txt",
  "echo hi && cat a.txt", "grep foo a.txt && cat b.txt", "grep foo *.txt"]) {
  out(`src ${command}`, src.collectBashReadFileSources(command));
}
out("selTail", src.selectReadContent("a\nb\nc\n", { filePath: "f", tailLines: 2 }));
out("selRange", src.selectReadContent("a\nb\nc", { filePath: "f", startLine: 2, endLine: 9 }));
out("selPast", src.selectReadContent("a", { filePath: "f", startLine: 5 }) ?? null);

const pdf = await import(`${H}/read-pdf.ts`);
for (const n of [1000, 1280, 2048, 20 * 1024 * 1024, 1.5 * 1024 * 1024 * 1024]) out(`pdfSize ${n}`, pdf.formatFileSize(n));
out("pdfB64", [Buffer.from("%PDF-1").toString("base64"), Buffer.from("ab").toString("base64")]);
