// safeArtifactName / safeRunIdSegment of workflow/expert/ids.ts.
// Run: HOME=$PWD/lanes/t19/scratch/home ./x js lanes/t19/ids_probe.ts
// Prints one JSON row per case: [input, safeArtifactName(input), safeRunIdSegment(input)].
const C = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const ids = await import(`${C}/core/src/workflow/expert/ids.ts`);
const inputs = [
  "", "abc", "a b c", "--x--", "...", "a.b.c", "Fix the bug!", "  spaces  ", "///", "a__b-.c",
  "\u00e9t\u00e9", "\ud83d\ude00x\ud83d\ude00", "run-1.2.3", "-", "x/y\\z", "tab\there", "A-Z_0-9",
];
// The rows are printed in ASCII: every UTF-16 unit above 0x7f becomes a JSON \u escape.
const ascii = (text: string) =>
  text.replace(/[\u0080-\uffff]/g, (unit) => "\\u" + unit.charCodeAt(0).toString(16).padStart(4, "0"));
for (const input of inputs) {
  console.log(ascii(JSON.stringify([input, ids.safeArtifactName(input), ids.safeRunIdSegment(input)])));
}
