// What the Read tool of the original does with an image, a video and a PDF file: the handler and the
// model content of the compiled `readToolEntry` (core tool/handlers/read.ts). The file system, the
// image processor and the PDF port are doubles in this script: it reads no file, starts no program
// and writes nothing but its record.
//
// Run:    HOME=$PWD/lanes/t23/scratch/home /usr/bin/node lanes/t23/read_media_probe.mjs [case ...]
//         (the fields of the cases on the terminal, no record)
// Record: the same line with the argument `record`; writes read_media_probe.out beside this file.
//
// node 26.15.0; 24.14.0, which the original pins, is not measured.
// A row: `input`; `model` ({ supportsPdf, supportsImage } or null: no model); `files` (path to
// { text, kind?, size?, error? }: `size` is what stat reports, `error` the code the read of the bytes
// throws); `image` (absent: no processor; { mediaType? } it answers bytes 1 2 3; { error }); `pdf`
// (absent: no port; { count?, pages?, error? }); `asked` the calls of the ports without their trace;
// then `output` with `content` (what the model sees) or `thrown` { type, message, context }.
import { writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

await import("./node_ts_hooks.mjs");
const packages = new URL(
  "../../../ref/ZCodium-build/apps/zcode-cli/packages/",
  import.meta.url,
);
const { readToolEntry } = await import(new URL("core/dist/tool/handlers/read.js", packages));
const { createFileSystemError, createImageProcessorError, PdfDocumentPortError } = await import(
  new URL("contracts/dist/index.js", packages)
);

const PDF = { supportsPdf: true, supportsImage: true };
const PNG = { "/w/a.png": { text: "PNG-bytes" } };
const DOCUMENT = { "/w/a.pdf": { text: "%PDF-1.4 bytes" } };
const PAGES = [
  { pageNumber: 3, data: [7, 8], mediaType: "image/jpeg" },
  { pageNumber: 2, data: [9], mediaType: "image/jpeg" },
];
const pdfCase = (path, extra = {}, pages) => ({
  input: { file_path: path, ...(pages === undefined ? {} : { pages }) },
  model: PDF,
  files: DOCUMENT,
  ...extra,
});

const CASES = {
  "image-png": { input: { file_path: "/w/a.png" }, files: PNG, image: {} },
  "image-upper-case-jpg": {
    input: { file_path: "/w/B.JPG" },
    files: { "/w/B.JPG": { text: "JPG" } },
    image: {},
  },
  "image-webp": { input: { file_path: "/w/c.webp" }, files: { "/w/c.webp": { text: "W" } }, image: {} },
  "image-gif": { input: { file_path: "/w/d.gif" }, files: { "/w/d.gif": { text: "G" } }, image: {} },
  "image-answered-as-bmp": {
    input: { file_path: "/w/a.png" },
    files: PNG,
    image: { mediaType: "image/bmp" },
  },
  "image-with-a-range": {
    input: { file_path: "/w/a.png", offset: 2, limit: 1 },
    files: PNG,
    image: {},
  },
  "image-refused-by-the-processor": {
    input: { file_path: "/w/a.png" },
    files: PNG,
    image: { error: "too_large" },
  },
  "image-without-a-processor": { input: { file_path: "/w/a.png" }, files: PNG },
  "image-too-large": {
    input: { file_path: "/w/a.png" },
    files: { "/w/a.png": { text: "x", error: "too_large" } },
    image: {},
  },
  "image-missing": { input: { file_path: "/w/none.png" }, files: {}, image: {} },
  "image-missing-with-a-namesake": { input: { file_path: "/w/a.jpg" }, files: PNG, image: {} },
  "image-not-allowed": {
    input: { file_path: "/w/a.png" },
    files: { "/w/a.png": { text: "x", error: "permission_denied" } },
    image: {},
  },
  "video-mp4": { input: { file_path: "/w/v.mp4" }, files: { "/w/v.mp4": { text: "MP4" } } },
  "video-mov": { input: { file_path: "/w/v.MOV" }, files: { "/w/v.MOV": { text: "MOV" } } },
  "video-webm": { input: { file_path: "/w/v.webm" }, files: { "/w/v.webm": { text: "WEBM" } } },
  "video-mkv": { input: { file_path: "/w/v.mkv" }, files: { "/w/v.mkv": { text: "MKV" } } },
  "video-m4v": { input: { file_path: "/w/v.m4v" }, files: { "/w/v.m4v": { text: "M4V" } } },
  "video-avi": { input: { file_path: "/w/v.avi" }, files: { "/w/v.avi": { text: "AVI" } } },
  "video-empty": { input: { file_path: "/w/v.mp4" }, files: { "/w/v.mp4": { text: "" } } },
  "video-too-large": {
    input: { file_path: "/w/v.mp4" },
    files: { "/w/v.mp4": { text: "x", error: "too_large" } },
  },
  "video-missing": { input: { file_path: "/w/none.mp4" }, files: {} },
  "pdf-whole": pdfCase("/w/a.pdf"),
  "pdf-whole-and-counted": pdfCase("/w/a.pdf", { pdf: { count: 3 } }),
  "pdf-count-unknown": pdfCase("/w/a.pdf", { pdf: {} }),
  "pdf-too-many-pages": pdfCase("/w/a.pdf", { pdf: { count: 5000 } }),
  "pdf-count-cancelled": pdfCase("/w/a.pdf", { pdf: { error: "cancelled" } }),
  "pdf-count-fails": pdfCase("/w/a.pdf", { pdf: { error: "io_error" } }),
  "pdf-without-its-mark": pdfCase("/w/a.pdf", { files: { "/w/a.pdf": { text: "no mark" } } }),
  "pdf-empty": pdfCase("/w/a.pdf", { files: { "/w/a.pdf": { text: "" } } }),
  "pdf-is-a-directory": pdfCase("/w/a.pdf", { files: { "/w/a.pdf": { text: "x", kind: "directory" } } }),
  "pdf-too-large": pdfCase("/w/a.pdf", { files: { "/w/a.pdf": { text: "%PDF-", size: 1e9 } } }),
  "pdf-grown-since-its-stat": pdfCase("/w/a.pdf", {
    files: { "/w/a.pdf": { text: "%PDF-", error: "too_large" } },
  }),
  "pdf-missing": pdfCase("/w/none.pdf"),
  "pdf-pages": pdfCase("/w/a.pdf", { pdf: { pages: PAGES }, image: {} }, "2-3"),
  "pdf-pages-too-many": pdfCase("/w/a.pdf", { pdf: { pages: PAGES }, image: {} }, "1-40"),
  "pdf-pages-without-images": pdfCase(
    "/w/a.pdf",
    { model: { supportsPdf: true, supportsImage: false }, pdf: { pages: PAGES }, image: {} },
    "2-3",
  ),
  "pdf-pages-without-a-port": pdfCase("/w/a.pdf", { image: {} }, "2-3"),
  "pdf-pages-without-a-processor": pdfCase("/w/a.pdf", { pdf: { pages: PAGES } }, "2-3"),
  "pdf-pages-locked": pdfCase("/w/a.pdf", { pdf: { error: "password_protected" }, image: {} }, "2-3"),
  "pdf-pages-refused-by-the-processor": pdfCase(
    "/w/a.pdf",
    { pdf: { pages: PAGES }, image: { error: "too_large" } },
    "2-3",
  ),
  "pdf-for-a-model-without-pdf": pdfCase("/w/a.pdf", {
    model: { supportsPdf: false, supportsImage: true },
  }),
  "pdf-without-a-model": pdfCase("/w/a.pdf", { model: null }),
};

const absent = (code, path) => createFileSystemError({ code, message: `fs ${code}: ${path}`, path });

function doubles(given, asked) {
  const ask = (name, { trace: _trace, data, ...rest }) =>
    asked.push({ name, ...rest, ...(data === undefined ? {} : { data: [...data] }) });
  const find = (path) => {
    const file = given.files[path];
    if (!file) throw absent("not_found", path);
    return file;
  };
  const refuse = (name) => async (request) => {
    ask(name, request);
    throw absent("invalid_path", request.path);
  };
  const fileSystemPort = {
    stat: async (request) => {
      ask("stat", request);
      const file = find(request.path);
      return {
        path: request.path,
        kind: file.kind ?? "file",
        sizeBytes: file.size ?? file.text.length,
        mtimeMs: 1,
      };
    },
    readBinaryFile: async (request) => {
      ask("readBinaryFile", request);
      const file = find(request.path);
      if (file.error) throw absent(file.error, request.path);
      const content = new Uint8Array(Buffer.from(file.text));
      return {
        path: request.path,
        content,
        bytesRead: content.length,
        sizeBytes: content.length,
      };
    },
    listDirectory: async (request) => {
      ask("listDirectory", request);
      return {
        path: request.path,
        entries: Object.keys(given.files).map((path) => ({
          name: path.slice(path.lastIndexOf("/") + 1),
          path,
          kind: "file",
        })),
      };
    },
    readTextFile: refuse("readTextFile"),
    readTextFileRange: refuse("readTextFileRange"),
  };
  const imageProcessorPort = given.image && {
    prepareForModel: async (request) => {
      ask("prepareForModel", request);
      if (given.image.error)
        throw createImageProcessorError({ code: given.image.error, message: "image refused" });
      return {
        data: new Uint8Array([1, 2, 3]),
        mediaType: given.image.mediaType ?? request.mediaType,
        originalWidth: 40,
        originalHeight: 30,
        width: 20,
        height: 15,
        resized: true,
        compressed: true,
        originalSizeBytes: request.data.length,
        strategy: "resized",
        transformedSizeBytes: 3,
      };
    },
  };
  const pdfDocumentPort = given.pdf && {
    getPageCount: async (request) => {
      ask("getPageCount", request);
      if (given.pdf.error) throw new PdfDocumentPortError(given.pdf.error, "pdf refused");
      return given.pdf.count;
    },
    renderPages: async (request) => {
      ask("renderPages", request);
      if (given.pdf.error) throw new PdfDocumentPortError(given.pdf.error, "pdf refused");
      return given.pdf.pages.map((page) => ({ ...page, data: new Uint8Array(page.data) }));
    },
  };
  return { fileSystemPort, imageProcessorPort, pdfDocumentPort };
}

async function play(name) {
  const given = { model: null, ...CASES[name] };
  const asked = [];
  const context = {
    ...doubles(given, asked),
    abortSignal: new AbortController().signal,
    model: given.model ? { properties: { inputFormat: given.model } } : undefined,
    sessionId: "session-1",
    toolCallId: "call-1",
    traceId: "trace-1",
    turnId: "turn-1",
    workingDirectory: "/w",
    workspaceRoot: "/w",
  };
  const row = { type: "read", name, ...given, asked };
  try {
    row.output = await readToolEntry.handler(given.input, context);
    row.content = readToolEntry.formatModelContent(row.output);
  } catch (error) {
    row.thrown = {
      type: error.type ?? null,
      message: error.message,
      context: error.context ?? null,
    };
  }
  return row;
}

const names = process.argv.slice(2);
if (names[0] === "record") {
  const rows = [{ type: "meta", node: process.versions.node, notMeasured: "24.14.0" }];
  for (const name of Object.keys(CASES)) rows.push(await play(name));
  writeFileSync(
    fileURLToPath(new URL("./read_media_probe.out", import.meta.url)),
    `${rows.map((row) => JSON.stringify(row)).join("\n")}\n`,
  );
  console.log(`rows ${rows.length}`);
} else {
  for (const name of names) {
    const row = await play(name);
    console.log(
      name,
      "| asked", row.asked.map((call) => call.name).join(),
      "| output", row.output?.type ?? row.output?.errorCode ?? "none", row.output?.message ?? "",
      "| content", Array.isArray(row.content) ? row.content.map((block) => block.type).join() : "text",
      "| thrown", row.thrown?.type ?? "none", row.thrown?.context?.code ?? "", row.thrown?.message ?? "",
    );
  }
}
