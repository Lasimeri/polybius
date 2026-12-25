// Rows of normalizeBotCurrentOptions (packages/services/src/bots/config.ts) for values that are no
// text: what it keeps, and whether the strict schema of the bots' file then accepts it.
//
//   HOME=$PWD/lanes/t26/scratch/home ./x js lanes/t26/bots_options_probe.ts small
//   HOME=$PWD/lanes/t26/scratch/home ./x js lanes/t26/bots_options_probe.ts record
import { existsSync, writeFileSync } from "node:fs";

const PACKAGES = "/path/to/polybius-dev/ref/ZCodium-build/packages";
const { normalizeBotCurrentOptions } = await import(`${PACKAGES}/services/src/bots/config.ts`);
const { botCurrentOptionsSchema } = await import(`${PACKAGES}/shared/src/bots.ts`);

const FIELDS = ["mode", "sandboxMode", "approvalPolicy"];
const VALUES: unknown[] = [5, 0, 1.5, true, false, "", " ", "0", "plan", null, [], {}, ["a"], { a: 1 }];

const mode = process.argv[2];
const inputs: Record<string, unknown>[] = [];
for (const field of FIELDS) for (const value of VALUES) inputs.push({ [field]: value });
inputs.push({ approvalPolicy: 1, sandboxMode: [2], mode: { b: 3 }, cli: "x", other: 4 });
inputs.push({ modelSelection: { providerId: "p", modelId: "m" }, mode: 7 });

const rows = (mode === "small" ? inputs.slice(0, 2) : inputs).map((input) => {
  const value = normalizeBotCurrentOptions(input);
  return {
    kind: "current", input, value, keys: Object.keys(value),
    schema_accepts: botCurrentOptionsSchema.safeParse(value).success,
  };
});
const text = `${[{ kind: "meta", rows: rows.length }, ...rows]
  .map((row) => JSON.stringify(row)).join("\n")}\n`;
if (/[^\n\x20-\x7e]/.test(text)) throw new Error("a row is not ASCII");
if (mode === "small") {
  for (const row of rows) console.log(JSON.stringify(row.value), row.schema_accepts);
} else if (mode === "record") {
  const out = new URL("./bots_options_probe.out", import.meta.url).pathname;
  if (existsSync(out)) throw new Error("the record stands already");
  writeFileSync(out, text);
  console.log(`rows ${rows.length + 1}, bytes ${text.length}`);
} else {
  throw new Error("small or record");
}
