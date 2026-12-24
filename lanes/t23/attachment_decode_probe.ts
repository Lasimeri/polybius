// What decodePromptAttachmentDataUrl of bootstrap/src/app/create-app.ts (lines 120 to 151) answers.
// The function is private there, so its text is cut out of the original's source and called.
// Run once: HOME=$PWD/lanes/t23/scratch/home ./x js lanes/t23/attachment_decode_probe.ts
// It writes attachment_decode_probe.out, one row per case:
//   {"name","content","fallback","max","answer":{"mediaType","hex"}}  or  "error":[NAME,MESSAGE]
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const source = readFileSync(
  join(
    import.meta.dir,
    "../../../Source_Examples/ZCodium/apps/zcode-cli/packages/bootstrap/src/app/create-app.ts",
  ),
  "utf-8",
);
const start = source.indexOf("function decodePromptAttachmentDataUrl(");
const text = source.slice(start, source.indexOf("\n}\n", start) + 3);
const script = new Bun.Transpiler({ loader: "ts" }).transformSync(
  `${text}\n(globalThis as any).decode = decodePromptAttachmentDataUrl;\n`,
);
(0, eval)(script);
type Decode = (
  content: string,
  fallback: string,
  max: number,
) => { bytes: Uint8Array; mediaType: string };
const decode = (globalThis as unknown as { decode: Decode }).decode;

const PNG = "image/png";
const cases: [name: string, content: string, fallback?: string, max?: number][] = [
  ["plain", "data:image/png;base64,iVBORw=="],
  ["scheme-upper", "DATA:image/png;base64,AAAA"],
  ["scheme-mixed", "dAtA:image/png;base64,AAAA"],
  ["no-scheme", "image/png;base64,AAAA"],
  ["no-scheme-short", "a,"],
  ["not-ascii-at-the-scheme", "dat\u00e1:image/png;base64,AAAA"],
  ["not-ascii-over-the-scheme", "data\u00e1image/png;base64,AAAA"],
  ["no-comma", "data:image/png;base64"],
  ["empty", ""],
  ["empty-payload", "data:image/png;base64,"],
  ["no-media-type", "data:;base64,AAAA"],
  ["blank-media-type", "data: \t ;base64,AAAA"],
  ["no-media-type-fallback-with-parameter", "data:;base64,AAAA", "Image/PNG; charset=x"],
  ["no-media-type-fallback-with-spaces", "data:;base64,AAAA", " image/png "],
  ["no-media-type-fallback-space-at-the-end", "data:;base64,AAAA", "image/png "],
  ["no-media-type-fallback-empty", "data:;base64,AAAA", ""],
  ["fallback-not-used", "data:video/mp4;base64,AAAA", "text/plain"],
  ["media-type-upper", "data:IMAGE/PNG;base64,AAAA"],
  ["media-type-spaces", "data:  image/png  ;base64,AAAA"],
  ["media-type-byte-order-mark", "data:\ufeffimage/png\u00a0;base64,AAAA"],
  ["media-type-next-line", "data:image/png\u0085;base64,AAAA"],
  ["media-type-next-line-first", "data:\u0085image/png;base64,AAAA"],
  ["media-type-sigma", "data:IMAGE/A\u03a3;base64,AAAA"],
  ["media-type-dotted-i", "data:IMAGE/\u0130;base64,AAAA"],
  ["media-type-pdf", "data:application/pdf;base64,JVBERg=="],
  ["media-type-pdf-upper", "data:Application/PDF;base64,JVBERg=="],
  ["media-type-pdf-longer", "data:application/pdfx;base64,JVBERg=="],
  ["media-type-video", "data:video/webm;base64,AAAA"],
  ["media-type-image-alone", "data:image;base64,AAAA"],
  ["media-type-image-slash", "data:image/;base64,AAAA"],
  ["media-type-text", "data:text/plain;base64,AAAA"],
  ["base64-alone", "data:base64,AAAA"],
  ["base64-upper", "data:image/png;BASE64,AAAA"],
  ["base64-spaces", "data:image/png; base64 ,AAAA"],
  ["base64-byte-order-mark", "data:image/png;\ufeffbase64,AAAA"],
  ["base64-next-line", "data:image/png;base64\u0085,AAAA"],
  ["base64-after-parameter", "data:image/png;charset=utf-8;base64,AAAA"],
  ["base64-before-parameter", "data:image/png;base64;charset=utf-8,AAAA"],
  ["base64-then-semicolon", "data:image/png;base64;,AAAA"],
  ["base64-missing", "data:image/png,AAAA"],
  ["payload-one-pad", "data:image/png;base64,QUI="],
  ["payload-loose-bits", "data:image/png;base64,QR=="],
  ["payload-three-pads", "data:image/png;base64,Q==="],
  ["payload-four-pads", "data:image/png;base64,===="],
  ["payload-pads-inside", "data:image/png;base64,QQ==QQ=="],
  ["payload-length-three", "data:image/png;base64,QUI"],
  ["payload-length-five", "data:image/png;base64,QUJDR"],
  ["payload-space", "data:image/png;base64,QU I"],
  ["payload-newline-at-the-end", "data:image/png;base64,QUJ\n"],
  ["payload-newline-after", "data:image/png;base64,QUJD\n"],
  ["payload-url-alphabet", "data:image/png;base64,-_-_"],
  ["payload-plus-slash", "data:image/png;base64,+/+/"],
  ["payload-comma", "data:image/png;base64,QUJD,QUJD"],
  ["payload-not-ascii", "data:image/png;base64,QUJ\u00e9"],
  ["at-the-limit", "data:image/png;base64,QUJD", PNG, 3],
  ["over-the-limit", "data:image/png;base64,QUJD", PNG, 2],
  ["at-the-limit-with-pads", "data:image/png;base64,QUJDRA==", PNG, 4],
  ["limit-zero-empty", "data:image/png;base64,", PNG, 0],
  ["limit-zero", "data:image/png;base64,QQ==", PNG, 0],
  ["limit-below-zero", "data:image/png;base64,", PNG, -1],
  ["not-media-and-invalid", "data:text/plain;base64,QU"],
  ["not-media-and-over-the-limit", "data:text/plain;base64,QUJD", PNG, 1],
  ["invalid-and-over-the-limit", "data:image/png;base64,QUJDQ", PNG, 1],
];

const ascii = (value: string) =>
  value.replace(/[\u007f-\uffff]/g, (unit) =>
    `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`,
  );
const rows = cases.map(([name, content, fallback = PNG, max = 1000]) => {
  const row: Record<string, unknown> = { name, content, fallback, max };
  try {
    const { bytes, mediaType } = decode(content, fallback, max);
    row.answer = { mediaType, hex: Buffer.from(bytes).toString("hex") };
  } catch (error) {
    row.error = [(error as Error).name, (error as Error).message];
  }
  return ascii(JSON.stringify(row));
});
writeFileSync(join(import.meta.dir, "attachment_decode_probe.out"), `${rows.join("\n")}\n`);
console.log(`${rows.length} rows`);
