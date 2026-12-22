// Lane t16 run 2: pins the expected values of the tests of crates/zc-tui/src/app_input.rs with
// the original's app-input.ts. Prints "label<TAB>json" lines.
// Run: HOME=$PWD/lanes/t16/scratch/home ./x js lanes/t16/input_probe.ts
const B = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const path = await import("node:path");
const SCRATCH = path.resolve("lanes/t16/scratch");
if (!process.env.HOME || !path.resolve(process.env.HOME).startsWith(SCRATCH)) {
  console.log("REFUSED: HOME must be inside", SCRATCH);
  process.exit(2);
}
const I = await import(`${B}/tui/src/app-input.ts`);
const out = (label: string, value: unknown) => console.log(`${label}\t${JSON.stringify(value === undefined ? "<undefined>" : value)}`);
const slash = (name: string, aliases: string[] = []) => ({ ...(aliases.length ? { aliases } : {}), name, summary: "", usage: "" });
const commands = [slash("model"), slash("compact", ["summarize"]), slash("clear"), slash("effort", ["variant"])];
const names = (list: any[]) => list.map((c) => c.name);
for (const draft of ["/c", "/SUM", "/c x", "c", "/"]) out(`filter ${draft}`, names(I.filterSlashCommands(draft, commands)));
for (const [sel, max] of [[3, 2], [-5, 3], [1, 0]]) {
  const w = I.visibleSlashCommandWindow(commands, sel, max);
  out(`window ${sel} ${max}`, [names(w.commands), w.selectedIndex, w.startIndex]);
}
for (const d of ["/model", "/model gl", "/modelx", " /model list ", "/models x"]) out(`model ${JSON.stringify(d)}`, I.modelCommandQuery(d));
for (const d of ["/variant hi", "/effort", "/efforth", "/effort\th"]) out(`effort ${JSON.stringify(d)}`, I.effortCommandQuery(d));
const drafts = [
  { id: 1, path: "src/a.rs", placeholder: "@src/a.rs", type: "file" },
  { dataUrl: "data:image/png;base64,AAAA", id: 2, mediaType: "image/png", placeholder: "[image #2]", type: "image" },
];
out("prompt", I.toPromptInput("see @src/a.rs and [image #2]", drafts));
out("plain", I.toPromptInput("plain", drafts));
let next = 10;
out(
  "drafts",
  I.toDraftAttachments(
    [
      { type: "file", path: "b.rs" },
      { type: "image", path: "[IMAGE #7]", content: "DATA:image/JPEG;base64,xx" },
      { type: "image", content: "data:image/bmp;base64,xx" },
      { type: "image", content: "data:image/gif;base64,xx" },
    ],
    () => ++next,
  ),
);
out("valid", [
  I.isValidClipboardImage({ dataUrl: "data:image/png;base64,A", mediaType: "image/png" }),
  I.isValidClipboardImage({ dataUrl: "data:image/png;base64,", mediaType: "image/png" }),
]);
