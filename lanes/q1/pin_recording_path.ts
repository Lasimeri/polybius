// Pins browserCommandSchema on recordingStatus outputPath values and cuaScroll number output.
import { browserCommandSchema } from "/path/to/polybius-dev/ref/ZCodium-build/packages/shared/src/browser-use/commands.ts";

for (const outputPath of [
  "out/a.WEBM",
  "/abs/a.webm",
  "C:\\a.webm",
  "a/../b.webm",
  "a//b.webm",
  "a\\\\b.webm",
  "a/./b.webm",
  "a/b/",
  "a/b.mp4",
  " a.webm ",
]) {
  const parsed = browserCommandSchema.safeParse({
    method: "recordingStatus",
    recordingId: "r",
    outputPath,
  });
  console.log(JSON.stringify(outputPath), parsed.success, parsed.success ? "" : parsed.error.issues[0]?.message);
}
console.log(
  JSON.stringify(
    browserCommandSchema.parse({ method: "cuaScroll", x: 1, y: 2.5, scrollX: 0, scrollY: 100 }),
  ),
);
