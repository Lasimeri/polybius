// Rows of importLegacyBotConfig and importLegacyBotState
// (packages/services/src/bots/storageMigration.ts), over values in memory alone.
//
//   HOME=$PWD/lanes/t26/scratch/home ./x js lanes/t26/bots_import_probe.ts small
//   HOME=$PWD/lanes/t26/scratch/home ./x js lanes/t26/bots_import_probe.ts record
import { existsSync, writeFileSync } from "node:fs";

const PACKAGES = "/path/to/polybius-dev/ref/ZCodium-build/packages";
const { importLegacyBotConfig, importLegacyBotState } = await import(
  `${PACKAGES}/services/src/bots/storageMigration.ts`
);

const PROVIDERS = [
  "builtin:bigmodel", "builtin:zai", "builtin:bigmodel-start-plan", "builtin:zai-start-plan",
  "builtin:bigmodel-coding-plan", "builtin:zai-coding-plan", "builtin:unknown", "builtin:",
  "account:zai-start-plan", "personal-proxy", "glm",
];
const chosen = { providerId: "deepseek", modelId: "model", options: { reasoningLevel: "low" } };

// Each entry is the options of one bot.
const options: unknown[] = [{}];
for (const provider of PROVIDERS) {
  options.push({ model: `${provider}/glm-5.3-flash`, thoughtLevel: "high" });
  options.push({ modelSelection: { providerId: provider, modelId: "glm-5.3-flash" } });
}
for (const model of [
  "model", "/model", "provider/", "/", "", " ", " provider/model ", "provider / model",
  "\ufeffprovider/model\u00a0", "a/b/c", "custom:deepseek:model", "custom:deepseek", "custom:",
  "custom::model", "custom:a%2Fb:c%20d", "custom:%20:model", "custom:a:%20", "custom:%zz:m",
  "custom:builtin:zai:glm-5.3-flash", "custom:builtin:unknown:m", "builtin:zapi/model",
  "custom:a/b", "custom:a:b/c", 5, null, true, ["a/b"], { a: 1 },
]) options.push({ model }, { model, thoughtLevel: "high" });
for (const thoughtLevel of ["", " ", " high ", 3, null, ["high"], "future-level"]) {
  options.push({ model: "deepseek/model", thoughtLevel }, { thoughtLevel });
}
for (const modelSelection of [
  chosen, null, "deepseek/model", {}, [], { providerId: "p" }, { providerId: " ", modelId: "m" },
  { providerId: " p ", modelId: " m " }, { providerId: "p", modelId: "m", other: 1 },
  { providerId: "p", modelId: "m", options: {} },
  { providerId: "p", modelId: "m", options: { reasoningLevel: "" } },
  { providerId: "p", modelId: "m", options: { other: 1 } },
  { modelId: "m", providerId: "p" },
  { providerId: "builtin:zai", modelId: "glm-5.3-flash", options: { reasoningLevel: "low" } },
]) options.push({ modelSelection }, { modelSelection, model: "old/one", thoughtLevel: "high" });
for (const mode of ["plan", "", " ", 5, 0, false, true, null, ["plan"], { a: 1 }]) {
  options.push({ mode });
}
options.push(
  { cli: "x", provider: "glm", sandboxMode: "s", approvalPolicy: "a", other: 4, mode: "plan" },
  { provider: "claude", model: "a/b" },
  { sandboxMode: 5, approvalPolicy: "" },
  { "10": 1, "2": 2, b: 3 },
);

type Row = Record<string, unknown>;
const rows: Row[] = [];
function row(which: "config" | "state", text: string): void {
  const run = which === "config" ? importLegacyBotConfig : importLegacyBotState;
  const output = run(JSON.parse(text));
  rows.push({
    kind: which, input: JSON.parse(text), output,
    again: run(JSON.parse(JSON.stringify(output))),
  });
}
const both = (config: string, state: string): void => {
  row("config", config);
  row("state", state);
};
for (const entry of options) {
  both(
    JSON.stringify({ version: 2, bots: [{ id: "b", currentOptions: entry, name: "n" }] }),
    JSON.stringify({ version: 2, bots: { b: { botId: "b", draftOptions: entry, updatedAt: 1 } } }),
  );
}
for (const text of [
  "null", "5", '"text"', "[]", "[1]", "{}", '{"bots":null}', '{"bots":5}', '{"bots":[]}',
  '{"bots":{}}', '{"other":1,"bots":[],"version":1}', '{"other":1,"bots":{},"version":1}',
  '{"bots":[5,null,"x",[1],{}]}', '{"bots":{"a":5,"b":null,"c":"x","d":[1],"e":{}}}',
  '{"bots":[{"currentOptions":null},{"currentOptions":"x"},{"currentOptions":[1]}]}',
  '{"bots":{"a":{"draftOptions":null},"b":{"draftOptions":"x"},"c":{"draftOptions":[1]}}}',
  '{"bots":{"z":{"draftOptions":{"model":"a/b"}},"10":{"draftOptions":{}},"2":{"botId":"2"}}}',
  '{"bots":{"__proto__":{"draftOptions":{"model":"a/b"}},"x":{}},"__proto__":{"y":1}}',
  '{"bots":[{"__proto__":{"y":1},"id":"b"}]}',
  '{"bots":{"a":{"__proto__":{"y":1},"draftOptions":{"__proto__":{"model":"a/b"}}}}}',
  '{"bots":[{"currentOptions":{"__proto__":{"modelSelection":1},"model":"a/b"}}]}',
]) both(text, text);

const mode = process.argv[2];
const shown = mode === "small" ? [rows[0], rows[1], rows[2], rows[3], rows[rows.length - 1]] : rows;
const escape = (text: string): string =>
  text.replace(/[^\x20-\x7e]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`);
const text = `${[{ kind: "meta", rows: shown.length }, ...shown]
  .map((entry) => escape(JSON.stringify(entry))).join("\n")}\n`;
if (mode === "small") {
  for (const entry of shown) console.log(entry.kind, escape(JSON.stringify(entry.output)));
} else if (mode === "record") {
  const out = new URL("./bots_import_probe.out", import.meta.url).pathname;
  if (existsSync(out)) throw new Error("the record stands already");
  writeFileSync(out, text);
  console.log(`rows ${shown.length + 1}, bytes ${text.length}`);
} else {
  throw new Error("small or record");
}
