// Differential probe of packages/shared/src/zcode-protocol-v4/transport.ts; the Rust tests of
// crates/zc-shared/src/zcode_protocol_v4/transport.rs pin these results.
import * as t from "/path/to/polybius-dev/ref/ZCodium-build/packages/shared/src/zcode-protocol-v4/transport.ts";

const show = (name: string, schema: { safeParse: (v: unknown) => { success: boolean; data?: unknown; error?: { issues: unknown } } }, input: unknown) => {
  const r = schema.safeParse(input);
  console.log(`${name}\t${r.success ? "ACCEPT\t" + JSON.stringify(r.data) : "REJECT\t" + JSON.stringify(r.error?.issues)}`);
};

console.log(`v4methods\t${Object.keys(t.V4_METHODS).length}\tnotifications\t${Object.keys(t.V4_NOTIFICATIONS).length}\tpageBytes\t${t.WORKFLOW_RUN_EVENTS_PAGE_LIMITS.maxBytes}`);
show("hello mismatch", t.helloMessageSchema, { kind: "hello", protocolVersion: 3, connectionId: "c", clientMode: "desktop-continuous", deliveryProfile: "replayable", serverTime: 1, capabilities: { nativeDialogs: true, localTerminal: true, binaryFrames: false, compression: "none" }, auth: {} });
show("begin zero", t.v4AttachmentBeginParamsSchema, { connectionId: "c", uploadId: "u1", sessionId: "s", fileName: "a.png", mime: "image/png", totalBytes: 0, totalChunks: 1, checksum: "sha256:" + "0".repeat(64) });
show("read index only", t.v4AttachmentReadParamsSchema, { sessionId: "s", ref: "r", offset: 0, limit: 1, attachmentIndex: 0 });
show("chunk bad base64", t.v4AttachmentChunkParamsSchema, { connectionId: "c", uploadId: "u1", sessionId: "s", chunkIndex: 0, dataBase64: "@@@@" });
show("chunk too big", t.v4AttachmentChunkParamsSchema, { connectionId: "c", uploadId: "u1", sessionId: "s", chunkIndex: 0, dataBase64: "QUJD".repeat(174763) });
