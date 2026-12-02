// Prints what the original answers for the cases pinned in the tests of lane t6's batch 4
// (attachment-media-resolver, attachments). Run from lanes/t6/scratch:
//   ../../../x js <absolute path of this file>
const H =
  "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/src/runtime/helpers";
const media = await import(`${H}/attachment-media-resolver.ts`);
const attachments = await import(`${H}/attachments.ts`);
const { createFileSystemError } = await import(
  "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/contracts/src/interfaces/file-system.port.ts"
);

const out = (label: string, value: unknown) =>
  console.log(`${label} => ${value === undefined ? "undefined" : JSON.stringify(value)}`);
const tryOut = async (label: string, f: () => Promise<unknown>) => {
  try {
    out(label, await f());
  } catch (error) {
    out(`${label} THROWS`, (error as Error).message);
  }
};
const trace = { traceId: "trace_1" };
const pdfBase64 = Buffer.from("%PDF-1.4\n").toString("base64");

// resolveInlineMediaAttachment
const inline = [
  ["image", { type: "image", content: "data:image/png;base64,iVBORw0KGgo=" }, "image/png", {}],
  ["image existing", { type: "image", content: "data:image/png;base64,iVBORw0KGgo=" }, "image/jpeg", { existingArtifactUri: "zcode-artifact://s/a1" }],
  ["image text type", { type: "image", content: "data:text/plain;base64,QQ==" }, "text/plain", {}],
  ["pdf invalid", { type: "pdf", content: "data:application/pdf;base64,!!", filename: "f.pdf", sizeBytes: 3 }, "application/pdf", {}],
  ["pdf valid", { type: "pdf", content: `data:application/pdf;base64,${pdfBase64}`, filename: "f.pdf" }, "application/pdf", {}],
  ["pdf empty", { type: "pdf", content: "data:application/pdf;base64," }, "application/pdf", {}],
  ["video valid", { type: "video", content: "data:video/mp4;base64,AAAA" }, "video/mp4", {}],
  ["video invalid", { type: "video", content: "data:video/mp4;base64,!!!", mimeType: "video/webm" }, "video/mp4", {}],
  ["video empty", { type: "video", content: "data:video/mp4;base64," }, "video/mp4", {}],
  ["file", { type: "file", content: "data:text/plain;base64,QQ==" }, "text/plain", {}],
] as const;
for (const [label, attachment, parsed, extra] of inline) {
  await tryOut(`inline ${label}`, () => media.resolveInlineMediaAttachment(attachment, 1, parsed, { traceContext: trace, ...extra }));
}

// resolveLocalMediaAttachment with a scripted file system
const fsFor = (script: {
  stat?: unknown;
  statThrows?: boolean;
  bytes?: Uint8Array;
  bytesThrow?: unknown;
  text?: string;
}) => ({
  async stat() {
    if (script.statThrows) throw new Error("stat failed");
    return script.stat;
  },
  async readBinaryFile(request: { path: string }) {
    if (script.bytesThrow) throw script.bytesThrow;
    const content = script.bytes ?? new Uint8Array();
    return { path: request.path, content, bytesRead: content.length, sizeBytes: content.length, revision: { id: "r1", hash: "h1" } };
  },
  async readTextFile(request: { path: string }) {
    return { path: request.path, content: script.text ?? "", encoding: "base64", bytesRead: 8, sizeBytes: 8, truncated: false, revision: { id: "r2", hash: "h2" } };
  },
});
const fileStat = (sizeBytes: number) => ({ path: "/w/x", kind: "file", sizeBytes });
const local = [
  ["stat throws", { type: "pdf", path: "docs/a.pdf" }, { statThrows: true }],
  ["directory", { type: "image", path: "pics" }, { stat: { path: "/w/pics", kind: "directory", sizeBytes: 0 } }],
  ["pdf", { type: "pdf", path: "docs/a.pdf" }, { stat: fileStat(9), bytes: new TextEncoder().encode("%PDF-1.4\n") }],
  ["pdf too large stat", { type: "pdf", path: "docs/a.pdf" }, { stat: fileStat(20 * 1024 * 1024 + 1) }],
  ["pdf too large read", { type: "pdf", path: "docs/a.pdf" }, { stat: fileStat(9), bytesThrow: createFileSystemError({ code: "too_large", message: "big" }) }],
  ["pdf read fails", { type: "pdf", path: "docs/a.pdf" }, { stat: fileStat(9), bytesThrow: new Error("io") }],
  ["pdf not pdf", { type: "pdf", path: "docs/a.pdf" }, { stat: fileStat(3), bytes: new Uint8Array([1, 2, 3]) }],
  ["image", { type: "image", path: "pics/a.png" }, { stat: fileStat(8), text: "iVBORw0KGgo=" }],
  ["image too large", { type: "image", path: "pics/a.png" }, { stat: fileStat(20 * 1024 * 1024 + 1) }],
  ["video", { type: "video", path: "clips/a.mov" }, { stat: fileStat(4), bytes: new Uint8Array([0, 0, 0, 1]) }],
  ["video empty", { type: "video", path: "clips/a.bin", mimeType: "video/webm" }, { stat: fileStat(4), bytes: new Uint8Array() }],
] as const;
for (const [label, attachment, script] of local) {
  await tryOut(`local ${label}`, () => media.resolveLocalMediaAttachment(attachment, 2, {
    fileSystemPort: fsFor(script), traceContext: trace, workingDirectory: "/w",
  }));
}

// summarizeTurnAttachmentsForEvent
out("summarize none", attachments.summarizeTurnAttachmentsForEvent(undefined));
out("summarize empty", attachments.summarizeTurnAttachmentsForEvent([]));
out("summarize", attachments.summarizeTurnAttachmentsForEvent([
  { type: "file", path: "/d/notes.md" },
  { type: "image", path: "/d/pic.JPG" },
  { type: "image", content: "data:image/webp;base64,AA" },
  { type: "url", content: "https://example.invalid/x" },
  { type: "url", path: "u" },
  { type: "file", content: "héllo", filename: "given.txt", mimeType: "text/x-given", sizeBytes: 42 },
  { type: "pdf", path: "data:application/pdf;base64,AA" },
  { type: "video" },
  { type: "file", path: "zcode-artifact://s/a" },
]));

// resolveTurnAttachments
const written: unknown[] = [];
const store = {
  async writeToolResultArtifact() {
    throw new Error("unused");
  },
  async writeToolResultBinaryArtifact(request: { content: Uint8Array }) {
    written.push({ ...request, content: Buffer.from(request.content).toString("utf8") });
    return { id: "a", uri: "zcode-artifact://s/t", path: "/store/text-attachment.txt", bytes: request.content.length, contentType: "text/plain", createdAt: new Date(0) };
  },
  async readToolResultArtifact(request: { uri: string }) {
    return { uri: request.uri, content: "data:text/plain;base64,aGVsbG8=", contentType: "text/plain", bytes: 1 };
  },
};
const resolveCases = [
  ["url", [{ type: "url", content: "https://example.invalid/x" }], {}],
  ["url fallback", [{ type: "url" }], {}],
  ["text content", [{ type: "file", path: "/d/a.txt", content: "body" }], {}],
  ["pdf text content", [{ type: "pdf", content: "not a data url", filename: "p.pdf", sizeBytes: 5 }], {}],
  ["image data", [{ type: "image", content: "data:image/png;base64,iVBORw0KGgo=" }], {}],
  ["text data url", [{ type: "file", content: "data:text/plain;base64,QQ==" }], {}],
  ["artifact without store", [{ type: "image", content: "zcode-artifact://s/x" }], {}],
  ["clipboard no store", [{ type: "file", content: "data:text/plain;base64,aGVsbG8=", sourceKind: "clipboard-text" }], {}],
  ["clipboard", [{ type: "file", content: "data:text/plain;base64,aGVsbG8=", sourceKind: "clipboard-text", filename: "paste.txt" }], { artifactStore: store, sessionId: "ses_1", turnId: "turn_1" }],
  ["topic history artifact", [{ type: "file", content: "zcode-artifact://s/h", sourceKind: "topic-history" }], { artifactStore: store, sessionId: "ses_1" }],
  ["clipboard bad encoding", [{ type: "file", content: "data:text/html;base64,aGVsbG8=", sourceKind: "clipboard-text" }], { artifactStore: store, sessionId: "ses_1" }],
  ["nothing", [{ type: "file" }], {}],
  ["local binary", [{ type: "file", path: "bin/a.so" }], { fileSystemPort: fsFor({ stat: fileStat(10) }) }],
  ["local directory", [{ type: "file", path: "src" }], { fileSystemPort: fsFor({ stat: { path: "/w/src", kind: "directory", sizeBytes: 0 } }) }],
  ["local clipboard", [{ type: "file", path: "tmp/paste.txt", sourceKind: "clipboard-text" }], { fileSystemPort: fsFor({ stat: fileStat(7) }) }],
  ["local stat throws", [{ type: "file", path: "a.txt" }], { fileSystemPort: fsFor({ statThrows: true }) }],
  ["local pdf", [{ type: "pdf", path: "docs/a.pdf" }], { fileSystemPort: fsFor({ statThrows: true }) }],
] as const;
for (const [label, list, extra] of resolveCases) {
  await tryOut(`resolve ${label}`, () => attachments.resolveTurnAttachments(list, { traceContext: trace, workingDirectory: "/w", ...extra }));
}
out("binary writes", written);
