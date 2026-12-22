// What the original's prepareJimpImageForModel and the image adapter's resizeToFit answer.
// Run: HOME=$PWD/lanes/t20/scratch/home ./x js lanes/t20/jimp_compression_probe.ts (writes lanes/t20/jimp_compression_probe.out)
// Writes the input images to lanes/t20/fixtures/ (replayed by crates/zc-adapters/src/image/
// {jimp_compression,index}.rs through include_bytes).
// Rows:
//   prep <case> <fixture> <mediaType> <maxDim> <maxRaw> <maxB64> <maxTokens> -> ok <strategy> <mime> <w>x<h> resized compressed origW origH origSize outSize
//                                                                            -> err <code> <message>
//   call <case> <n> <mime> <w>x<h> <options> <bytes>   (every encode of the ladder, in order; informational)
//   resize <case> ... (adapter resizeToFit)
import { mkdirSync, writeFileSync } from "node:fs";
const ROOT = "/path/to/polybius-dev/ref/ZCodium-build";
const { Jimp } = await import(`${ROOT}/node_modules/jimp/dist/esm/index.js`).catch(() => import("jimp"));
const P = `${ROOT}/apps/zcode-cli/packages/adapters/src/image`;
const { prepareJimpImageForModel } = await import(`${P}/jimp-compression.ts`);
const { createJimpImageProcessorAdapter } = await import(`${P}/index.ts`);

const FIX = "/path/to/polybius-dev/Rust-Port/lanes/t20/fixtures";
mkdirSync(FIX, { recursive: true });
const OUT: string[] = [];
const console = { log: (line: string) => { OUT.push(line); } };
process.on("beforeExit", () => {
  writeFileSync("/path/to/polybius-dev/Rust-Port/lanes/t20/jimp_compression_probe.out", OUT.join("\n") + "\n");
  globalThis.console.log(`wrote ${OUT.length} lines`);
});

function make(w: number, h: number, kind: "noise" | "solid" | "gradient"): InstanceType<typeof Jimp> {
  const img = new Jimp({ width: w, height: h, color: 0x2060a0ff });
  let s = 0x9e3779b9 >>> 0;
  const d = img.bitmap.data;
  for (let i = 0; i < w * h; i++) {
    if (kind === "noise") {
      s ^= s << 13; s >>>= 0; s ^= s >>> 17; s ^= s << 5; s >>>= 0;
      d[i * 4] = s & 255; d[i * 4 + 1] = (s >>> 8) & 255; d[i * 4 + 2] = (s >>> 16) & 255; d[i * 4 + 3] = 255;
    } else if (kind === "gradient") {
      const x = i % w, y = Math.floor(i / w);
      d[i * 4] = (x * 255 / w) | 0; d[i * 4 + 1] = (y * 255 / h) | 0; d[i * 4 + 2] = 128; d[i * 4 + 3] = 255;
    }
  }
  return img;
}

const fixtures: Record<string, Buffer> = {};
async function fixture(name: string, w: number, h: number, kind: "noise" | "solid" | "gradient", mime: string) {
  const buf = await make(w, h, kind).getBuffer(mime as never);
  writeFileSync(`${FIX}/${name}`, buf);
  fixtures[name] = buf;
}
await fixture("noise64.png", 64, 64, "noise", "image/png");
await fixture("solid200x100.png", 200, 100, "solid", "image/png");
await fixture("noise200x100.png", 200, 100, "noise", "image/png");
await fixture("grad300x150.jpg", 300, 150, "gradient", "image/jpeg");
await fixture("grad48x24.gif", 48, 24, "gradient", "image/gif");
await fixture("noise1200x600.png", 1200, 600, "noise", "image/png");
writeFileSync(`${FIX}/tiny.webp`, Buffer.from("RIFF\x1a\x00\x00\x00WEBPVP8 ", "latin1"));
fixtures["tiny.webp"] = Buffer.from("RIFF\x1a\x00\x00\x00WEBPVP8 ", "latin1");
writeFileSync(`${FIX}/garbage.bin`, Buffer.from("not an image at all"));
fixtures["garbage.bin"] = Buffer.from("not an image at all");
for (const [n, b] of Object.entries(fixtures)) console.log(`fixture\t${n}\t${b.byteLength}`);

// Which JPEG quality Jimp uses when getBuffer gets no options (the "resized" strategy of a JPEG).
{
  const g = make(100, 50, "gradient");
  const none = (await g.getBuffer("image/jpeg" as never)).byteLength;
  for (const q of [75, 90, 100]) {
    const sized = (await g.getBuffer("image/jpeg" as never, { quality: q } as never)).byteLength;
    console.log(`jpegdefault\tq${q}\t${sized === none}\t${none}\t${sized}`);
  }
}

// Record every encode: wrap getBuffer on the Jimp prototype.
const calls: string[] = [];
const proto = Object.getPrototypeOf(make(1, 1, "solid"));
const orig = proto.getBuffer;
proto.getBuffer = async function (mime: string, opts?: unknown) {
  const out = await orig.call(this, mime, opts);
  calls.push(`${mime}\t${this.bitmap.width}x${this.bitmap.height}\t${opts ? JSON.stringify(opts) : "-"}\t${out.byteLength}`);
  return out;
};

type Case = [string, string, string, number, number, number, number | undefined];
// case fixture mediaType maxDim maxRaw maxB64 maxTokens
const cases: Case[] = [
  ["fits-original", "noise64.png", "image/png", 2048, 1e7, 1e7, undefined],
  ["png-within-over-budget", "noise64.png", "image/png", 2048, 8000, 1e7, undefined],
  ["png-oversize-solid", "solid200x100.png", "image/png", 100, 1e7, 1e7, undefined],
  ["png-oversize-noise", "noise200x100.png", "image/png", 100, 1e7, 1e7, undefined],
  ["png-oversize-noise-tight", "noise200x100.png", "image/png", 100, 3000, 1e7, undefined],
  ["jpeg-oversize", "grad300x150.jpg", "image/jpeg", 100, 1e7, 1e7, undefined],
  ["jpeg-within-tight", "grad300x150.jpg", "image/jpeg", 2048, 2500, 1e7, undefined],
  ["gif-oversize", "grad48x24.gif", "image/gif", 24, 1e7, 1e7, undefined],
  ["gif-within-fits", "grad48x24.gif", "image/gif", 2048, 1e7, 1e7, undefined],
  ["big-noise-fallback", "noise1200x600.png", "image/png", 2048, 9000, 1e7, undefined],
  ["too-large", "noise64.png", "image/png", 2048, 10, 1e7, undefined],
  ["tokens-tight", "noise64.png", "image/png", 2048, 1e7, 1e7, 1000],
  ["webp-fits", "tiny.webp", "image/webp", 2048, 1e7, 1e7, undefined],
  ["webp-over", "tiny.webp", "image/webp", 2048, 5, 1e7, undefined],
  ["garbage", "garbage.bin", "image/png", 2048, 5, 1e7, undefined],
  ["empty", "-", "image/png", 2048, 5, 1e7, undefined],
  ["bad-dim", "noise64.png", "image/png", 0, 5, 1e7, undefined],
];
for (const [name, fx, mt, dim, raw, b64, tok] of cases) {
  calls.length = 0;
  const data = fx === "-" ? new Uint8Array(0) : fixtures[fx];
  let row: string;
  try {
    const r = await prepareJimpImageForModel({ data, mediaType: mt, maxDimension: dim, maxRawBytes: raw, maxBase64Bytes: b64, maxTokens: tok });
    row = `ok\t${r.strategy}\t${r.mediaType}\t${r.width ?? "-"}x${r.height ?? "-"}\t${r.resized}\t${r.compressed}\t${r.originalWidth ?? "-"}\t${r.originalHeight ?? "-"}\t${r.originalSizeBytes}\t${r.transformedSizeBytes}`;
  } catch (e) {
    row = `err\t${(e as { code?: string }).code ?? "-"}\t${(e as Error).message}`;
  }
  console.log(`prep\t${name}\t${fx}\t${mt}\t${dim}\t${raw}\t${b64}\t${tok ?? "-"}\t${row}`);
  calls.forEach((c, i) => console.log(`call\t${name}\t${i}\t${c}`));
}

const adapter = createJimpImageProcessorAdapter();
type R = [string, string, string, number];
const resizes: R[] = [
  ["within", "noise64.png", "image/png", 64],
  ["png-down", "solid200x100.png", "image/png", 50],
  ["jpeg-down", "grad300x150.jpg", "image/jpeg", 100],
  ["png-as-jpeg", "solid200x100.png", "image/jpeg", 40],
  ["gif-down", "grad48x24.gif", "image/gif", 10],
  ["webp", "tiny.webp", "image/webp", 1],
  ["bad-dim", "noise64.png", "image/png", 0],
  ["garbage", "garbage.bin", "image/png", 10],
];
for (const [name, fx, mt, dim] of resizes) {
  calls.length = 0;
  let row: string;
  try {
    const r = await adapter.resizeToFit({ data: fixtures[fx], mediaType: mt, maxDimension: dim });
    row = `ok\t${r.mediaType}\t${r.width ?? "-"}x${r.height ?? "-"}\t${r.originalWidth ?? "-"}x${r.originalHeight ?? "-"}\t${r.resized}\t${Buffer.compare(Buffer.from(r.data), fixtures[fx]) === 0 ? "same" : "new"}`;
  } catch (e) {
    row = `err\t${(e as { code?: string }).code ?? "-"}\t${(e as Error).message}`;
  }
  console.log(`resize\t${name}\t${fx}\t${mt}\t${dim}\t${row}`);
  calls.forEach((c, i) => console.log(`call\t${name}\t${i}\t${c}`));
}
