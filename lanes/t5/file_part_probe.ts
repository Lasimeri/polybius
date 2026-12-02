// Prints what the original answers for the values pinned in agent/file_part_hydration.rs.
// Run from lanes/t5/scratch: ../../../x js /path/to/polybius-dev/Rust-Port/lanes/t5/file_part_probe.ts
const SRC = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/src";
const { filePartToContentBlock, projectPersistedToolMediaContent } = await import(`${SRC}/agent/file-part-hydration.ts`);

const out = (section: string, value: unknown) => console.log(`${section}\t${JSON.stringify(value)}`);
const text = (value: string) => ({ value, start: 0, end: value.length });
const part = (extra: Record<string, unknown>) => ({ id: "prt_1", sessionID: "sess_1", messageID: "msg_1", type: "file", ...extra });
const store = {
  async readToolResultArtifact({ uri }: { uri: string }) {
    if (uri === "zcode-artifact://broken") throw new Error("gone");
    if (uri === "zcode-artifact://empty") return { uri, content: "data:image/png;base64,", contentType: "text/plain", bytes: 0 };
    return { uri, content: "data:image/png;base64,QUJD", contentType: "text/plain", bytes: 26 };
  },
};

const cases: [string, any, boolean][] = [
  ["local_ref_reference", part({ mime: "text/plain", url: "file:///a.txt", metadata: { storageKind: "local_ref", pathReferenceText: "see a.txt" } }), false],
  ["inline_image", part({ mime: "image/png", filename: "shot.png", url: "data:image/png;base64,QUJD", metadata: { sizeBytes: 3, sha256: "abc" } }), false],
  ["wildcard_image", part({ mime: "image/*", url: "data:IMAGE/JPEG;base64,QUJD" }), false],
  ["wildcard_image_odd_url", part({ mime: "image/*", url: "data:;base64,QUJD" }), false],
  ["video", part({ mime: "video/mp4", url: "data:video/mp4;base64,QUJD", source: { type: "file", path: "/w/v.mp4", text: text("@v.mp4") } }), false],
  ["pdf", part({ mime: "Application/PDF; charset=x", filename: "doc.pdf", url: "data:application/pdf;base64,QUJD" }), false],
  ["text_preview", part({ mime: "text/markdown", url: "file:///r.md", metadata: { preview: { text: "# hi" } } }), false],
  ["local_ref_label_source", part({ mime: "text/plain", url: "file:///a.txt", source: { type: "file", path: "/w/a.txt", text: text("@a.txt") }, metadata: { storageKind: "local_ref" } }), false],
  ["local_ref_label_original", part({ mime: "audio/wav", url: "file:///s.wav", metadata: { storageKind: "local_ref", originalUrl: "https://x/s.wav" } }), false],
  ["artifact_image", part({ mime: "image/png", url: "zcode-artifact://img", source: { type: "file", path: "/w/i.png", text: text("@i.png") } }), true],
  ["artifact_image_no_store", part({ mime: "image/png", filename: "i.png", url: "zcode-artifact://img", source: { type: "file", path: "/w/i.png", text: text("@i.png") } }), false],
  ["artifact_broken", part({ mime: "image/png", filename: "i.png", url: "zcode-artifact://broken" }), true],
  ["artifact_empty", part({ mime: "image/png", url: "zcode-artifact://empty" }), true],
  ["metadata_artifact", part({ mime: "application/pdf", url: "file:///d.pdf", source: { type: "symbol", path: "/w/d.pdf", range: {}, name: "d", kind: 1, text: text("@d.pdf") }, metadata: { artifactUri: "zcode-artifact://pdf" } }), true],
  ["resource", part({ mime: "application/octet-stream", url: "data:application/octet-stream;base64,QUJD", source: { type: "resource", clientName: "srv", uri: "mcp://srv/r", text: text("@r") } }), false],
  ["plain_label", part({ mime: "application/zip", filename: "z.zip", url: "file:///z.zip" }), false],
  ["plain_label_no_name", part({ mime: "application/zip", url: "file:///z.zip" }), false],
];
for (const [name, p, withStore] of cases) out(`block.${name}`, await filePartToContentBlock(p, withStore ? store : undefined));

const blocks = [{ type: "text", text: "A" }, { type: "image", mediaType: "image/png", dataUrl: "data:image/png;base64,QUJD" }];
const layouts: [string, unknown][] = [
  ["undefined", undefined],
  ["empty", []],
  ["object", { type: "text", text: "x" }],
  ["valid", [{ type: "text", text: "before" }, { type: "attachment", attachmentIndex: 1 }, { type: "attachment", attachmentIndex: 0 }]],
  ["missing_index", [{ type: "attachment", attachmentIndex: 2 }]],
  ["fraction", [{ type: "attachment", attachmentIndex: 0.5 }]],
  ["negative", [{ type: "attachment", attachmentIndex: -1 }]],
  ["float_integer", [{ type: "attachment", attachmentIndex: 1.0 }]],
  ["bad_entry", [{ type: "text", text: 3 }]],
  ["null_entry", [null]],
  ["array_entry", [[]]],
];
for (const [name, layout] of layouts) out(`layout.${name}`, projectPersistedToolMediaContent(layout, blocks) ?? null);
