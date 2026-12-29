// What services/src/providers/codexConfigToml.ts writes for a config, and whether the original's
// one reader of that file (settings-sync/settingsSyncService.ts, line 1079: smol-toml's `parse`)
// reads the text back to the same config.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/codex_config_toml_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/codex_config_toml_probe.mjs record
//
// Every config is invented; no file of any program is opened.
import { existsSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { fileURLToPath, pathToFileURL } from "node:url";

await import("../t23/node_ts_hooks.mjs");
const out = fileURLToPath(new URL("./codex_config_toml_probe.out", import.meta.url));
const taken = existsSync(out);
const SERVICES = "/path/to/polybius-dev/ref/ZCodium-build/packages/services";
const { stringifyCodexConfigToml } = await import(`${SERVICES}/src/providers/codexConfigToml.ts`);
const resolved = createRequire(`${SERVICES}/package.json`).resolve("smol-toml");
const { parse, stringify } = await import(pathToFileURL(resolved).href);
const rows = [{ kind: "meta", node: process.version }];

const isRecord = (value) => typeof value === "object" && value !== null && !Array.isArray(value);
// Keys in one order and every leaf with its type, so that two configs compare by content.
const leaf = (value) =>
  value instanceof Date ? `date ${value.toISOString()}` : `${typeof value} ${Object.is(value, -0) ? "-0" : value}`;
const sorted = (value) =>
  Array.isArray(value)
    ? value.map(sorted)
    : isRecord(value) && !(value instanceof Date)
      ? { table: Object.keys(value).sort().map((key) => [key, sorted(value[key])]) }
      : leaf(value);
const same = (left, right) => JSON.stringify(sorted(left)) === JSON.stringify(sorted(right));
// The config that the file is meant to say: without the misplaced headers.
const meant = (config) => {
  const copy = structuredClone(config);
  if (!isRecord(copy.model_providers)) return copy;
  for (const provider of Object.values(copy.model_providers)) {
    if (!isRecord(provider) || !isRecord(provider.query_params)) continue;
    if (!Object.hasOwn(provider.query_params, "http_headers")) continue;
    delete provider.query_params.http_headers;
    if (Object.keys(provider.query_params).length === 0) delete provider.query_params;
  }
  return copy;
};
const attempt = (run) => {
  try {
    return { value: run() };
  } catch (error) {
    return { error: `${error.name}: ${error.message.split("\n")[0]}` };
  }
};
const read = (text, config) => {
  const parsed = attempt(() => parse(text));
  if (parsed.error !== undefined) return parsed.error;
  return same(parsed.value, config) ? "equal" : "differs";
};
const row = (kind, name, config, shown) => {
  const written = attempt(() => stringifyCodexConfigToml(config));
  if (written.error !== undefined) {
    rows.push({ kind, case: name, config: shown, error: written.error });
    return;
  }
  const text = written.value;
  const expected = attempt(() => meant(config)).value;
  const plain = attempt(() => stringify(expected)).value;
  rows.push({
    kind, case: name, config: shown, text, read: read(text, expected),
    // Two candidates for a cure: the text without the rewriting, and DEL as an escape.
    plain, plainRead: read(plain, expected),
    escapedRead: read(text.replace(/\x7f/g, "\\u007f"), expected),
  });
};
const headers = { "X-Title": "demo", "User-Agent": "demo/1" };
const provider = (fields, id = "demo") => ({ model_providers: { [id]: fields } });
const configs = {
  "empty": {},
  "no-providers": { model: "m", nested: { a: 1 } },
  "providers-string": { model_providers: "text" },
  "providers-array": { model_providers: [{ http_headers: headers }] },
  "providers-empty": { model_providers: {} },
  "provider-string": { model_providers: { demo: "text", other: { http_headers: headers } } },
  "headers-with-fields": provider({ name: "n", http_headers: headers, wire_api: "responses" }),
  "headers-alone": provider({ http_headers: headers }),
  "headers-empty": provider({ name: "n", http_headers: {} }),
  "headers-empty-alone": provider({ http_headers: {} }),
  "headers-string": provider({ http_headers: "text" }),
  "headers-array": provider({ http_headers: ["a"] }),
  "headers-array-of-tables": provider({ name: "n", http_headers: [{ a: 1 }] }),
  "quoted-id": provider({ name: "n", http_headers: headers }, "Provider Demo"),
  "dotted-id": provider({ name: "n", http_headers: headers }, "a.b"),
  "quote-in-id": provider({ name: "n", http_headers: headers }, "a\"b"),
  "newline-in-id": provider({ name: "n", http_headers: headers }, "a\nb"),
  "empty-id": provider({ name: "n", http_headers: headers }, ""),
  "del-in-id": provider({ name: "n", http_headers: headers }, "a\x7fb"),
  "unicode-id": provider({ name: "n", http_headers: headers }, "\u00e9\u4e2d"),
  "proto-id": JSON.parse("{\"model_providers\":{\"__proto__\":{\"name\":\"n\",\"query_params\":{\"http_headers\":{\"a\":\"b\"}},\"http_headers\":{\"a\":\"b\"}}}}"),
  "number-ids": { model_providers: { b: { http_headers: headers }, 10: { http_headers: headers }, 2: { name: "two", http_headers: headers } } },
  "two-providers": { model_provider: "a", model_providers: { a: { name: "a", http_headers: headers }, b: { name: "b", http_headers: headers } }, tail: { x: 1 } },
  "query-params": provider({ name: "n", query_params: { v: "1" }, http_headers: headers }),
  "query-params-alone": provider({ query_params: { v: "1" }, http_headers: headers }),
  "query-params-after": provider({ http_headers: headers, query_params: { v: "1" } }),
  "misplaced-only": provider({ name: "n", query_params: { http_headers: { a: "old" } } }),
  "misplaced-with-others": provider({ name: "n", query_params: { v: "1", http_headers: { a: "old" } }, http_headers: headers }),
  "misplaced-and-right": provider({ name: "n", query_params: { http_headers: { a: "old" } }, http_headers: headers }),
  "misplaced-string": provider({ name: "n", query_params: { http_headers: "old" } }),
  "misplaced-alone": provider({ query_params: { http_headers: { a: "old" } } }),
  "tables-around": { first: { a: 1 }, model_providers: { demo: { http_headers: headers } }, last: { b: 2 } },
  "array-tables-around": { list: [{ a: 1 }, { b: 2 }], model_providers: { demo: { http_headers: headers } }, more: [{ c: 3 }] },
  "header-number": provider({ name: "n", http_headers: { a: 1, b: 1.5, c: true } }),
  "header-array": provider({ name: "n", http_headers: { a: ["x", 1], b: [] } }),
  "header-table": provider({ name: "n", http_headers: { a: { b: "c" } } }),
  "header-table-and-text": provider({ name: "n", http_headers: { t: "x", a: { b: "c" } } }),
  "header-empty-table": provider({ name: "n", http_headers: { t: "x", a: {} } }),
  "header-array-of-tables": provider({ name: "n", http_headers: { t: "x", a: [{ b: "c" }] } }),
  "header-tables-in-array": provider({ name: "n", http_headers: { t: "x", a: [{ b: "c" }, 1] } }),
  "header-names": provider({ name: "n", http_headers: { "": "empty", "a b": "blank", "a\"b": "quote", "\u00e9": "accent", 7: "seven", z: "z", 1: "one" } }),
  "header-del-name": provider({ name: "n", http_headers: { "a\x7fb": "v" } }),
  "header-del-value": provider({ name: "n", http_headers: { a: "v\x7fw" } }),
  "header-controls": provider({ name: "n", http_headers: { a: "tab\tline\nreturn\rback\\slash \"q\" \b\f\x00\x1b", b: "\u2028\u0085\u{4e2d}" } }),
  "text-like-a-header": provider({ name: "[model_providers.demo]", note: "x\n[model_providers.demo.http_headers]\ny", http_headers: { a: "[b]" } }),
  "deep-providers": { profiles: { p: { model_providers: { demo: { http_headers: headers } } } } },
  "null-top": { a: null, b: 1 },
  "null-table": { t: { a: null } },
  "null-provider": { model_providers: { demo: null, other: { name: "n" } } },
  "null-field": provider({ name: null, http_headers: headers }),
  "null-header": provider({ name: "n", http_headers: { a: null, b: "x" } }),
  "null-in-array": { a: [1, null] },
  "null-in-misplaced": provider({ name: "n", query_params: { http_headers: { a: null } } }),
  "null-in-header-array": provider({ name: "n", http_headers: { a: [null] } }),
};
for (const [name, config] of Object.entries(configs)) row("config", name, config, config);
const numbers = [0, 1, -1, 1.5, -0.25, 1e-7, 5e-324, 1e15, 9007199254740991, -9007199254740991, 9007199254740992, -9007199254740992, 1e17, 123456789012345680000, 1e21, 1.7976931348623157e308];
for (const number of numbers) {
  row("number", `plain ${number}`, { a: number }, { a: number });
  const config = provider({ name: "n", http_headers: { a: number } });
  row("number", `header ${number}`, config, config);
}
// What JSON cannot hold: the row names the value.
const specials = { nan: NaN, inf: Infinity, "-inf": -Infinity, "-0": -0, date: new Date(0), undefined: undefined, bigint: 10n };
for (const [name, value] of Object.entries(specials)) {
  row("special", `plain ${name}`, { a: value }, null);
  row("special", `header ${name}`, provider({ name: "n", http_headers: { a: value } }), null);
}

const ascii = (value) => JSON.stringify(value).replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`);
const lines = rows.map(ascii);
const leaks = lines.filter((line) => /1TB|\/home\b|\/media\//.test(line)).length;
const summary = `rows ${rows.length}, leaks ${leaks}`;
if (process.argv[2] === "small") {
  for (const line of lines.filter((_, index) => rows[index].case === process.argv[3])) console.log(line);
  console.log(summary);
} else if (process.argv[2] === "record") {
  if (taken || leaks > 0) {
    console.log(`not written: exists ${taken}, leaks ${leaks}`);
    process.exitCode = 1;
  } else {
    writeFileSync(out, `${lines.join("\n")}\n`);
    console.log(summary);
  }
}
