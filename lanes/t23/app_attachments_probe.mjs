// Lane t23 run 50, the tenth step: the attachments of the app object, lines 895 to 931 and 1012 to
// 1118 of the ORIGINAL's bootstrap/src/app/create-app.ts. The compiled file is loaded with one more
// export: its own text of the two ranges, wrapped as a function of the five locals they close
// over. The app is not opened; the ports are doubles that record their arguments.
// Run from the repository: HOME=$PWD/lanes/t23/scratch/home /usr/bin/node lanes/t23/app_attachments_probe.mjs
// node 26.15.0; 24.14.0 is not measured (no row holds an error text of the engine).
// One JSON object per case, in app_attachments_probe.out:
//   { case, call, input, message, artifact, stat, media, prime, file, bytes, out, calls }
//   message:  the parts of the saved message, [type, mime, url, artifactUri]: null is a message that
//             is not there, a fourth member of null is metadata without an address.
//   artifact, stat, media, file, bytes: what the port answers; { error } is a failure; "absent" is a
//             store without the optional method; a missing member is a port that must not be asked.
//   prime:    "ready", "fails", "never" (a promise that does not settle) or "absent".
//   out:      { value } or { error: [name, message, code] }; bytes are text of one unit a byte.
//   calls:    [method, arguments]; the call id of an upload is replaced by whether it has its form.
import { readFileSync, writeFileSync } from "node:fs";
import { registerHooks } from "node:module";
import { fileURLToPath } from "node:url";

await import("./node_ts_hooks.mjs");
const MARKS = [
  "        const resolvePromptAttachment = async (input) => {\n",
  "        return {\n            sessionId,\n",
  "            readToolResultArtifact: (uri) => ",
  "            ...sessionFacade,\n",
];
registerHooks({
  load(url, context, next) {
    if (!url.endsWith("/bootstrap/dist/app/create-app.js")) return next(url, context);
    const source = readFileSync(fileURLToPath(url), "utf8");
    const at = MARKS.map((mark) => {
      if (source.split(mark).length !== 2) throw new Error(`a mark does not stand once: ${mark}`);
      return source.indexOf(mark);
    });
    if (!at.every((place, index) => index === 0 || place > at[index - 1])) throw new Error("the marks are out of order");
    return {
      format: "module", shortCircuit: true,
      source: `${source}\nexport const PROBE = (sessionStore, sessionId, artifactStore, fileSystemPort, traceContext) => {\n`
        + `${source.slice(at[0], at[1])}return {\n${source.slice(at[2], at[3])}};\n};\n`,
    };
  },
});
const { PROBE } = await import("../../../ref/ZCodium-build/apps/zcode-cli/packages/bootstrap/dist/app/create-app.js");

const TRACE = { traceId: "trace_a" };
const URI = "zcode-artifact://sess_a/one";
const PNG = "data:image/png;base64,YWJj";
const failure = (message, name = "StoreError", code) => Object.assign(new Error(message), { name }, code === undefined ? {} : { code });
const text = (bytes) => Buffer.from(bytes).toString("latin1");
const rows = [];

const run = async (name, call, input, ports = {}) => {
  const calls = [];
  const answer = (method, given, make = (value) => value) => (args) => {
    calls.push([method, args]);
    if (given === undefined) throw new Error(`${name}: ${method} was asked`);
    if (given !== null && given.error) return Promise.reject(failure(...given.error));
    return Promise.resolve(make(given));
  };
  const store = {
    messageWithParts: answer("messageWithParts", ports.message, (parts) => parts === null ? undefined : {
      info: {},
      parts: parts.map(([type, mime, url, artifactUri]) => type === "text"
        ? { type, text: mime }
        : { type, mime, url, ...(artifactUri === undefined ? {} : { metadata: artifactUri === null ? {} : { artifactUri } }) }),
    }),
  };
  const artifacts = {
    writeToolResultArtifact: (args) => {
      const { toolCallId, ...rest } = args;
      calls.push(["writeToolResultArtifact", { ...rest, toolCallId: /^prompt-attachment-upload-[0-9a-z]{8,9}-[0-9a-z]{1,8}$/.test(toolCallId) }]);
      return ports.artifact?.error ? Promise.reject(failure(...ports.artifact.error)) : Promise.resolve({ uri: URI });
    },
    readToolResultArtifact: answer("readToolResultArtifact", ports.artifact, (content) => ({ uri: URI, content })),
  };
  if (ports.stat !== "absent") artifacts.statToolResultArtifact = answer("statToolResultArtifact", ports.stat);
  if (ports.media !== "absent") artifacts.ensureMediaAttachmentPath = answer("ensureMediaAttachmentPath", ports.media);
  if (ports.prime !== "absent") {
    artifacts.primeMediaAttachmentPath = ({ bytes, ...rest }) => {
      calls.push(["primeMediaAttachmentPath", { ...rest, bytes: text(bytes) }]);
      if (ports.prime === "never") return new Promise(() => {});
      return ports.prime === "fails" ? Promise.reject(failure("disk")) : Promise.resolve({ status: "ready", path: "/x" });
    };
  }
  const files = {
    readBinaryFile: answer("readBinaryFile", ports.bytes, (content) => ({ content: Buffer.from(content, "latin1") })),
    stat: answer("stat", ports.file),
  };
  const app = PROBE(store, "sess_a", artifacts, files, TRACE);
  const given = call === "writePromptAttachment" ? { ...input, bytes: Buffer.from(input.bytes, "latin1") } : call === "readToolResultArtifact" ? input.uri : input;
  let out;
  try {
    const value = await app[call](given);
    out = { value: value.bytes === undefined ? value : { ...value, bytes: text(value.bytes) } };
  } catch (error) {
    out = { error: [error.name, error.message, error.code ?? null] };
  }
  rows.push({ case: name, call, input, ...ports, out, calls });
};

const at = (attachmentIndex, more = {}) => ({ ref: "/live/a.png", mime: "image/live", messageId: "m1", attachmentIndex, ...more });
const read = (name, input, ports) => run(name, "readPromptAttachment", { maxBytes: 100, ...input }, ports);
const stat = (name, input, ports) => run(name, "statPromptAttachment", input, ports);
const preview = (name, input, ports) => run(name, "resolvePromptAttachmentPreviewSource", input, ports);
const write = (name, mime, ports = {}) => run(name, "writePromptAttachment", { fileName: "a.png", mime, bytes: "a\u00ff\u0000c" }, ports);
const saved = [["text", "hello"], ["file", "image/png", "/saved/one.png"], ["text", "x"], ["file", "video/mp4", "data:video/mp4;base64,YWJj", URI]];

await run("tool artifact", "readToolResultArtifact", { uri: "u" }, { artifact: "content" });
await run("tool artifact fails", "readToolResultArtifact", { uri: "u" }, { artifact: { error: ["gone"] } });
// Which reference is meant.
await read("no message id", { ref: "/live/a.png", mime: "image/live", attachmentIndex: 0 }, { bytes: "abc" });
await read("empty message id", at(0, { messageId: "" }), { bytes: "abc" });
await read("no index", { ref: "/live/a.png", mime: "image/live", messageId: "m1" }, { bytes: "abc" });
await read("no such message", at(0), { message: null, bytes: "abc" });
await read("message fails", at(0), { message: { error: ["locked"] } });
await read("first file part", at(0), { message: saved, bytes: "abc" });
await read("second file part has an artifact", at(1), { message: saved, artifact: PNG });
await read("no such part yet", at(2), { message: saved, bytes: "abc" });
await read("url is an artifact", at(0), { message: [["file", "image/png", URI]], artifact: PNG });
await read("artifact before an artifact url", at(0), { message: [["file", "image/png", "zcode-artifact://sess_a/two", URI]], artifact: PNG });
await read("metadata without an address", at(0), { message: [["file", "image/png", URI, null]], artifact: PNG });
await read("empty address", at(0), { message: [["file", "image/png", "/saved/one.png", ""]], bytes: "abc" });
await read("data url leaves the given ref", at(0), { message: [["file", "image/png", PNG]], bytes: "abc" });
// Reading.
await read("given artifact", { ref: URI, mime: "image/live" }, { artifact: "data:;base64,YWJj" });
await read("artifact scheme in capitals is a path", { ref: "ZCODE-ARTIFACT://a", mime: "image/live" }, { bytes: "abc" });
await read("artifact fails", { ref: URI, mime: "image/live" }, { artifact: { error: ["gone"] } });
await read("artifact is no data url", { ref: URI, mime: "image/live" }, { artifact: "plain" });
await read("artifact is no media", { ref: URI, mime: "image/live" }, { artifact: "data:text/plain;base64,YWJj" });
await read("artifact at the limit", { ref: URI, mime: "image/live", maxBytes: 3 }, { artifact: PNG });
await read("artifact over the limit", { ref: URI, mime: "image/live", maxBytes: 2 }, { artifact: PNG });
await read("file fails", { ref: "/live/a.png", mime: "image/live" }, { bytes: { error: ["no such file", "FileSystemPortError", "not_found"] } });
// Metadata alone.
const facts = { bytes: 7, contentType: "text/plain" };
await stat("stat artifact", at(1), { message: saved, stat: { ...facts, mtimeMs: 1.5 } });
await stat("stat artifact without a time", at(1), { message: saved, stat: facts });
await stat("stat artifact without a type", at(1), { message: saved, stat: { ...facts, contentType: "" } });
await stat("stat not offered", at(1), { message: saved, stat: "absent" });
await stat("stat artifact fails", at(1), { message: saved, stat: { error: ["gone"] } });
await stat("stat given artifact is a path", { ref: URI, mime: "image/live" }, { file: { kind: "file", sizeBytes: 3 } });
await stat("stat file", at(0), { message: saved, file: { kind: "file", sizeBytes: 3, mtimeMs: 0 } });
for (const kind of ["directory", "symlink", "missing", "other"]) await stat(`stat ${kind}`, at(0), { message: saved, file: { kind, sizeBytes: 0 } });
await stat("stat file fails", at(0), { message: saved, file: { error: ["denied", "FileSystemPortError", "permission_denied"] } });
// Where a video is played from.
await preview("preview image", at(0), { message: saved });
await preview("preview video in capitals", { ref: "/v.mp4", mime: "Video/mp4" });
await preview("preview copy", at(1), { message: saved, media: { status: "ready", path: "/copy/v.mp4" } });
await preview("preview blank copy", at(1), { message: saved, media: { status: "ready", path: " \ufeff" } });
await preview("preview copy unsupported", at(1), { message: saved, media: { status: "unsupported" } });
await preview("preview copy fails", at(1), { message: saved, media: { error: ["disk"] } });
await preview("preview copy not offered", at(1), { message: saved, media: "absent" });
await preview("preview absolute path", { ref: "/v.mp4", mime: "video/mp4" });
await preview("preview relative path", { ref: "v.mp4", mime: "video/mp4" });
await preview("preview given artifact", { ref: URI, mime: "video/mp4" });
await preview("preview message fails", at(0), { message: { error: ["locked"] } });
// Storing. `prime` is one of the words above.
for (const mime of ["image/png", "video/mp4", "application/pdf", " Application/PDF ; x=1", "IMAGE/png", "application/pdfx", "text/plain", ""]) {
  await write(`write ${JSON.stringify(mime)}`, mime, { prime: "ready" });
}
for (const prime of ["fails", "never", "absent"]) await write(`write, copy ${prime}`, "image/png", { prime });
await write("write fails", "image/png", { prime: "ready", artifact: { error: ["full"] } });

const ascii = (line) => line.replace(/[^\x20-\x7e]/g, (unit) => "\\u" + unit.charCodeAt(0).toString(16).padStart(4, "0"));
const record = rows.map((row) => ascii(JSON.stringify(row))).join("\n") + "\n";
if (/home|1TB|NVMe/.test(record)) throw new Error("a fact of the machine stands in the record");
writeFileSync(fileURLToPath(new URL("app_attachments_probe.out", import.meta.url)), record);
console.log(JSON.stringify({ node: process.version, rows: rows.length, bytes: record.length, errors: rows.filter((row) => row.out.error).length }));
