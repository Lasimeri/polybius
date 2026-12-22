// handlers/read-video.ts and read-image.ts over scripted fake ports (nothing is read from disk).
// Run from lanes/t7/scratch: HOME=$PWD ../../../x js /path/to/polybius-dev/Rust-Port/lanes/t7/readers_probe.ts
const C = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const rv = await import(`${C}/core/src/tool/handlers/read-video.ts`);
const ri = await import(`${C}/core/src/tool/handlers/read-image.ts`);
// The handlers' `@zcode/contracts` is the dist build; `instanceof` needs that same instance.
const contracts = await import(`${C}/contracts/dist/index.js`);

const show = (label: string, value: unknown) => console.log(`${label}\t${JSON.stringify(value ?? null)}`);
const err = async (f: () => Promise<unknown>) => { try { return await f(); } catch (e: any) { return { type: e.type, message: e.message, context: e.context, recoverable: e.recoverable }; } };
const seen: unknown[] = [];
const fs = (bytes: number[] | "too_large" | "not_found") => ({
  readBinaryFile: async (req: any) => {
    seen.push(req);
    if (bytes === "too_large" || bytes === "not_found") throw contracts.createFileSystemError({ code: bytes, message: `fs ${bytes}`, path: req.path });
    return { path: req.path, content: new Uint8Array(bytes), bytesRead: bytes.length, sizeBytes: bytes.length };
  },
});
const base = { toolCallId: "c", sessionId: "s", traceId: "t", turnId: "u" };
show("vOk", await rv.readVideoFile("/v.mp4", "video/mp4", { ...base, fileSystemPort: fs([65, 66, 67]) }));
show("vEmpty", await err(() => rv.readVideoFile("/v.mp4", "video/mp4", { ...base, fileSystemPort: fs([]) })));
show("vLarge", await err(() => rv.readVideoFile("/v.mp4", "video/mp4", { ...base, fileSystemPort: fs("too_large") })));
show("vNoFs", await err(() => rv.readVideoFile("/v.mp4", "video/mp4", base)));
show("seen", seen);

const processor = (result: any) => ({
  prepareForModel: async (req: any) => {
    seen.push({ ...req, data: Array.from(req.data) });
    if (result === "error") throw contracts.createImageProcessorError({ code: "too_large", message: "img too big" });
    return result;
  },
});
seen.length = 0;
const prepared = { data: new Uint8Array([1, 2, 3]), mediaType: "image/webp", originalWidth: 4000, originalHeight: 3000, width: 2000, height: 1500, resized: true, compressed: true, originalSizeBytes: 3, strategy: "resized", transformedSizeBytes: 3 };
show("iOk", await ri.readImageFile("/a.png", "image/png", { ...base, fileSystemPort: fs([9, 9]), imageProcessorPort: processor(prepared) }));
show("iOddMime", (await ri.readImageFile("/a.png", "image/png", { ...base, fileSystemPort: fs([9]), imageProcessorPort: processor({ ...prepared, mediaType: "image/bmp" }) })).mimeType);
show("iProcErr", await err(() => ri.readImageFile("/a.png", "image/png", { ...base, fileSystemPort: fs([9]), imageProcessorPort: processor("error") })));
show("iLarge", await err(() => ri.readImageFile("/a.png", "image/png", { ...base, fileSystemPort: fs("too_large"), imageProcessorPort: processor(prepared) })));
show("iNoProc", await err(() => ri.readImageFile("/a.png", "image/png", { ...base, fileSystemPort: fs([9]) })));
show("seen", seen);
show("infer", ["/A.JPG", "/b.jpeg", "/c.png", "/d.gif", "/e.WebP", "/f.bmp"].map((p) => ri.inferImageMimeFromPath(p) ?? null));
