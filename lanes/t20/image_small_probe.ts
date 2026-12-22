// What the original's image-budget.ts, webp-passthrough.ts and jimp-media.ts answer.
// Run: HOME=$PWD/lanes/t20/scratch/home ./x js lanes/t20/image_small_probe.ts
// Replayed by crates/zc-adapters/src/image/{image_budget,webp_passthrough,jimp_media}.rs.
const P = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/adapters/src/image";
const { createImageBudget, fitsImageBudget, validatePrepareRequest } = await import(`${P}/image-budget.ts`);
const { prepareWebpPassthrough } = await import(`${P}/webp-passthrough.ts`);
const { normalizeMediaType, jimpOutputMediaType } = await import(`${P}/jimp-media.ts`);

// fits: length maxBase64 maxRaw maxTokens ratio result
const fits: [number, number, number, number | undefined, number | undefined][] = [
  [0, 1, 1, undefined, undefined],
  [3, 4, 3, undefined, undefined],
  [4, 8, 3, undefined, undefined],
  [4, 7, 100, undefined, undefined],
  [4, 8, 100, undefined, undefined],
  [300, 400, 300, 50, undefined],
  [300, 400, 300, 49, undefined],
  [301, 404, 301, 51, undefined],
  [301, 404, 301, 50, undefined],
  [100, 1000, 1000, 34, 0.25],
  [100, 1000, 1000, 33, 0.25],
  [1, 4, 1, 0, undefined],
];
for (const [len, b64, raw, tokens, ratio] of fits) {
  const budget = createImageBudget({ maxBase64Bytes: b64, maxRawBytes: raw, maxTokens: tokens, tokenToBase64CharRatio: ratio } as never);
  console.log(`fits\t${len}\t${b64}\t${raw}\t${tokens ?? "-"}\t${ratio ?? "-"}\t${fitsImageBudget(Buffer.alloc(len), budget)}`);
}
const validations: [number, number, number][] = [[1, 1, 1], [0, 1, 1], [-5, 1, 1], [1, 0, 1], [1, 1, 0], [0, 0, 0]];
for (const [d, b, r] of validations) {
  let out = "ok";
  try {
    validatePrepareRequest({ maxDimension: d, maxBase64Bytes: b, maxRawBytes: r } as never);
  } catch (error) {
    out = `${(error as { code: string }).code} ${(error as Error).message}`;
  }
  console.log(`validate\t${d}\t${b}\t${r}\t${out}`);
}
const webp: [number, number, number][] = [[10, 16, 10], [10, 15, 10], [10, 16, 9], [0, 1, 1]];
for (const [len, b64, raw] of webp) {
  let out: string;
  try {
    const r = prepareWebpPassthrough(Buffer.alloc(len, 7), { maxDimension: 10, maxBase64Bytes: b64, maxRawBytes: raw } as never);
    out = `ok ${r.mediaType} ${r.originalSizeBytes} ${r.transformedSizeBytes} ${r.strategy} ${r.resized || r.compressed}`;
  } catch (error) {
    out = `error ${(error as Error).message}`;
  }
  console.log(`webp\t${len}\t${b64}\t${raw}\t${out}`);
}
for (const value of ["image/jpg", "IMAGE/JPG", "image/JPEG", "image/png", "image/gif", "image/webp", "image/bmp", "image/tiff", "text/plain", ""]) {
  console.log(`normalize\t${value}\t${normalizeMediaType(value)}`);
}
const outputs: [string, string | undefined][] = [
  ["image/png", undefined], ["image/jpeg", "image/png"], ["image/webp", "image/gif"], ["image/webp", undefined],
  ["image/bmp", undefined], ["image/tiff", undefined], ["image/JPEG", "image/jpeg"], ["image/jpg", "image/webp"], ["x", "image/bmp"],
];
for (const [requested, detected] of outputs) {
  console.log(`output\t${requested}\t${detected ?? "-"}\t${jimpOutputMediaType(requested, detected)}`);
}
