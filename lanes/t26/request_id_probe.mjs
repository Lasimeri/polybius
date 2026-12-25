// Rows of the original for providers/api/requestIdHeaders.ts, under node: the engine's own Headers
// class decides which names and values pass.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/request_id_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/request_id_probe.mjs record
//
// Every header is invented. A random id is written as its form: "UUID" when it is a UUID of version 4.
import { existsSync, writeFileSync } from "node:fs";

await import("../t23/node_ts_hooks.mjs");
const SERVICES = "/path/to/polybius-dev/ref/ZCodium-build/packages/services/src";
const original = await import(`${SERVICES}/providers/api/requestIdHeaders.ts`);
const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/;
const masked = (pairs) => pairs.map(([name, value]) => [name, UUID.test(value) ? "UUID" : value]);
const attempt = (run, given) => {
  try {
    return { pairs: masked(run()) };
  } catch (error) {
    // An error text that holds a value is not recorded, only that it does.
    const holdsValue = given.some(([, value]) => value !== "" && error.message.includes(value));
    return { throws: error.name, holdsValue, ...(holdsValue ? {} : { message: error.message }) };
  }
};

const cases = [
  ["empty", []],
  ["one", [["Accept", "a/b"]]],
  ["order", [["Zeta", "1"], ["alpha", "2"], ["Mid", "3"]]],
  ["id-lower", [["x-request-id", "given"], ["b", "1"]]],
  ["id-upper", [["B", "1"], ["X-Request-ID", "given"]]],
  ["id-empty", [["x-request-id", ""]]],
  ["id-blank", [["x-request-id", "  "]]],
  ["id-near", [["x-request-id2", "given"]]],
  ["value-empty", [["a", ""]]],
  ["value-trimmed", [["a", " \t\r\n b c \r\n\t "]]],
  ["value-form-feed", [["a", "\u000cb\u000c"]]],
  ["value-inner-line", [["a", "b\nc"]]],
  ["value-inner-return", [["a", "b\rc"]]],
  ["value-inner-null", [["a", "b\u0000c"]]],
  ["value-inner-tab", [["a", "b\tc"]]],
  ["value-control", [["a", "b\u0001c"]]],
  ["value-delete", [["a", "b\u007fc"]]],
  ["value-latin", [["a", "b\u00e9c"]]],
  ["value-last-byte", [["a", "b\u00ffc"]]],
  ["value-wide", [["a", "b\u0100c"]]],
  ["name-empty", [["", "v1"]]],
  ["name-space", [["a b", "v1"]]],
  ["name-end-space", [["a ", "v1"]]],
  ["name-colon", [["a:b", "v1"]]],
  ["name-line", [["a\nb", "v1"]]],
  ["name-latin", [["\u00e9", "v1"]]],
  ["name-wide", [["\u0100", "v1"]]],
  ["name-marks", [["!#$%&'*+-.^_`|~9", "v1"]]],
  ["name-number", [["b", "1"], ["10", "2"], ["9", "3"]]],
  ["name-proto", [["__proto__", "v1"], ["a", "1"]]],
  ["bad-second", [["a", "1"], ["b c", "v1"]]],
  ["bad-value-then-name", [["a", "b\nc"], ["b c", "v1"]]],
  ["wide-value-then-name", [["b c", "v1"], ["a", "b\u0100c"]]],
  ["bad-name-and-value", [["b c", "d\ne"]]],
  ["two-spellings", [["Accept", "1"], ["b", "2"], ["accept", "3"]]],
  ["two-cookies", [["Cookie", "a=1"], ["cookie", "b=2"]]],
  ["two-set-cookies", [["Set-Cookie", "a=1"], ["b", "2"], ["set-cookie", "b=2"]]],
  ["two-ids", [["X-Request-Id", "one"], ["x-request-id", "two"]]],
  ["same-name-twice", [["a", "1"], ["b", "2"], ["a", "3"]]],
];

const rows = [
  { kind: "meta", node: process.version },
  { kind: "constant", value: original.REQUEST_ID_HEADER_NAME },
];
const both = (name, form, given, make) => {
  rows.push({
    kind: "headers", name, form, given,
    answer: attempt(() => [...original.withRequestIdHeader(make())], given),
  });
  rows.push({
    kind: "record", name, form, given,
    answer: attempt(() => Object.entries(original.withRequestIdHeaderRecord(make())), given),
  });
};
both("none", "none", [], () => undefined);
for (const [name, given] of cases) {
  both(name, "pairs", given, () => given.map((pair) => [...pair]));
  if (new Set(given.map(([key]) => key)).size === given.length && name !== "name-proto") {
    both(name, "object", given, () => Object.fromEntries(given));
  }
  let accepted = true;
  try {
    new Headers(given);
  } catch {
    accepted = false;
  }
  if (accepted) both(name, "headers", given, () => new Headers(given));
}
// Two calls give two ids, and the caller's own headers stay as they were.
const own = new Headers({ a: "1" });
const ids = [original.withRequestIdHeader(own), original.withRequestIdHeader(own)].map((it) => it.get("x-request-id"));
rows.push({ kind: "ids", differ: ids[0] !== ids[1], inputKeepsItsNames: [...own.keys()] });

const ascii = (value) => JSON.stringify(value).replace(
  /[\u007f-\uffff]/g,
  (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`,
);
const out = new URL("request_id_probe.out", import.meta.url);
if (process.argv[2] === "small") {
  for (const row of rows.filter((it) => ["order", "value-wide", "name-space", "value-inner-line"].includes(it.name))) {
    console.log(row.kind, row.name, row.form, ascii(row.answer));
  }
} else if (process.argv[2] === "record" && !existsSync(out)) {
  writeFileSync(out, `${rows.map(ascii).join("\n")}\n`);
  console.log(`${rows.length} rows`);
} else {
  console.log("nothing written: say small or record, and a record is written once");
}
