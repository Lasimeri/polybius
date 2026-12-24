// Lane t18: what the original's toMcpRunResult (packages/node-repl-host/src/result.ts) makes of the result
// of a run. A row holds the run as JSON and the answer as the text of JSON.stringify, so its key order
// counts. The kind "not_json" holds what JSON cannot carry. Node 24.14.0, which the original pins, is not
// measured.
// Run: HOME=$PWD/lanes/t18/scratch/home /usr/bin/node lanes/t18/node_repl_result_probe.mjs
import { readFileSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { asLine, guard } from "./browser_script.mjs";

const { here } = guard("node_repl_result_probe");
const host = resolve(here, "../../../ref/ZCodium-build/apps/zcode-cli/packages/node-repl-host");
const { toMcpRunResult } = await import(`${host}/src/result.ts`);
const facts = {
  runtime: "node",
  runtime_version: process.versions.node,
  original: "source",
  host_version: JSON.parse(readFileSync(`${host}/package.json`, "utf8")).version,
};

const INDICES = "zcode/browserScreenshotContentIndices";
const APP = "zcode/nodeReplCuaApp";
const ASSOCIATIONS = "zcode.cua/app-associations-v1";
const EMITTED = "zcode/nodeReplEmittedImage";
const image = (base64, mimeType = "image/png") => ({ base64, mimeType });
const block = (data) => ({ type: "image", data, mimeType: "image/png" });
const text = (it) => ({ type: "text", text: it });
const embedded = (it) => JSON.stringify(it);

const runs = {
  nothing: { logs: "" },
  a_result: { logs: "", result: "42" },
  an_empty_result: { logs: "", result: "" },
  logs_alone: { logs: "one\ntwo" },
  logs_and_a_result: { logs: "one\n", result: "2" },
  an_error: { logs: "before", error: { name: "TypeError", message: "broken", stack: "TypeError: broken\n    at x" } },
  an_error_with_an_empty_message: { logs: "before", error: { name: "Error", message: "" } },
  an_error_after_images: { logs: "", error: { name: "Error", message: "broken" }, images: [image("QUJD")] },
  an_image: { logs: "", images: [image("QUJD")] },
  images_logs_and_a_result: { logs: "seen", result: "ok", images: [image("QUJD"), image("REVG", "image/jpeg")] },
  no_images_in_a_list: { logs: "", images: [], structuredResults: [] },
  a_browser_screenshot: { logs: "", images: [image("QUJD"), image("REVG")], browserScreenshotImageIndices: [1] },
  indices_without_an_image: { logs: "", result: "1", browserScreenshotImageIndices: [0] },
  no_indices_in_a_list: { logs: "", images: [image("QUJD")], browserScreenshotImageIndices: [] },
  meta: { logs: "", result: "1", responseMeta: { b: 1, a: { c: null }, 7: "seven" } },
  an_empty_meta: { logs: "", result: "1", responseMeta: {} },
  forged_keys: {
    logs: "",
    result: "1",
    responseMeta: { first: 1, [INDICES]: [0], second: 2, [APP]: { appKey: "forged" }, [ASSOCIATIONS]: {}, third: 3 },
  },
  only_forged_keys: { logs: "", result: "1", responseMeta: { [INDICES]: [0] } },
  a_forged_image_mark: { logs: "", result: "1", responseMeta: { [EMITTED]: "forged", other: 1 } },
  a_forged_image_mark_and_an_image: { logs: "", images: [image("QUJD")], responseMeta: { [EMITTED]: "forged", other: 1 } },
  an_app: { logs: "", result: "1", cuaApp: { appKey: "com.example.notes", displayName: "Notes" } },
  an_app_without_a_name: { logs: "", result: "1", responseMeta: { [APP]: 1, z: 1 }, cuaApp: { appKey: "x" } },
  an_app_and_an_error: { logs: "", error: { name: "Error", message: "broken" }, cuaApp: { appKey: "x" } },

  embedded: { logs: "log", result: embedded({ content: [text("inner")] }) },
  embedded_after_an_arrow: { logs: "", result: ` => ${embedded({ content: [text("inner")] })} ` },
  embedded_whole: {
    logs: "log",
    result: embedded({ _meta: { b: 2, [APP]: 1 }, structuredContent: { s: 1 }, isError: true, content: [block("QUJD"), text("inner")], more: 1 }),
    responseMeta: { a: 1, b: 1 },
    images: [image("REVG")],
  },
  embedded_not_an_error: { logs: "", result: embedded({ content: [text("inner")], isError: false }) },
  embedded_with_wrong_types: { logs: "", result: embedded({ content: [text("inner")], isError: "yes", structuredContent: "s", _meta: 5 }) },
  embedded_with_lists: { logs: "", result: embedded({ content: [text("inner")], structuredContent: [1], _meta: ["x"] }) },
  embedded_with_nulls: { logs: "", result: embedded({ content: [text("inner")], structuredContent: null, _meta: null }) },
  embedded_without_blocks: { logs: "", result: embedded({ content: [] }) },
  embedded_block_without_a_type: { logs: "", result: embedded({ content: [text("inner"), { text: "x" }] }) },
  embedded_block_that_is_null: { logs: "", result: embedded({ content: [null] }) },
  embedded_content_no_list: { logs: "", result: embedded({ content: "x" }) },
  embedded_a_list: { logs: "", result: embedded([text("inner")]) },
  embedded_broken: { logs: "", result: '{"content":[' },
  embedded_with_text_behind: { logs: "", result: `${embedded({ content: [text("inner")] })} x` },
  embedded_behind_two_arrows: { logs: "", result: `=>=> ${embedded({ content: [text("inner")] })}` },
  embedded_behind_a_mark: { logs: "", result: `\ufeff\u00a0${embedded({ content: [text("inner")] })}\u2028` },
  embedded_behind_a_next_line: { logs: "", result: `\u0085${embedded({ content: [text("inner")] })}` },
  embedded_and_an_error: { logs: "", result: embedded({ content: [text("inner")] }), error: { name: "Error", message: "broken" } },

  structured: { logs: "", result: "lost", structuredResults: [{ content: [text("s")] }] },
  structured_and_logs: { logs: "log", structuredResults: [{ content: [text("s")] }] },
  structured_without_blocks: { logs: "", result: "lost", structuredResults: [{ content: [] }] },
  structured_and_an_embedded_text: { logs: "", result: embedded({ content: [text("inner")] }), structuredResults: [{ content: [text("s")] }] },
  structured_two: {
    logs: "",
    responseMeta: { a: 0, k: 0 },
    structuredResults: [
      { content: [block("QUJD"), text("one")], structuredContent: { n: 1 }, _meta: { a: 1, x: 1 } },
      { content: [block("REVG"), text("two")], structuredContent: { n: 2 }, isError: true, _meta: { a: 2 } },
      { content: [text("three")] },
    ],
  },
  structured_null_content: { logs: "", structuredResults: [{ content: [text("s")], structuredContent: { n: 1 } }, { content: [], structuredContent: null }] },
  structured_wrong_types: { logs: "", structuredResults: [{ content: [text("s")], structuredContent: "s", isError: "yes", _meta: "ab" }] },
  structured_error_null: { logs: "", structuredResults: [{ content: [text("s")], isError: null }] },
  structured_error_false: { logs: "", structuredResults: [{ content: [text("s")], isError: false }] },
  structured_meta_null: { logs: "", structuredResults: [{ content: [text("s")], _meta: null }] },
  structured_meta_a_list: { logs: "", structuredResults: [{ content: [text("s")], _meta: ["x", null] }] },
  structured_meta_a_number: { logs: "", structuredResults: [{ content: [text("s")], _meta: 5 }] },
  structured_meta_false: { logs: "", structuredResults: [{ content: [text("s")], _meta: false }] },
  structured_and_the_same_image: { logs: "", images: [image("QUJD"), image("REVG")], structuredResults: [{ content: [block("QUJD")] }] },
  structured_image_without_data: { logs: "", images: [image("QUJD")], structuredResults: [{ content: [{ type: "image" }] }] },
  structured_and_an_error: {
    logs: "log",
    error: { name: "Error", message: "broken" },
    images: [image("REVG")],
    structuredResults: [{ content: [block("QUJD"), text("s")], structuredContent: { n: 1 } }],
  },
  structured_image_and_text_pairs: { logs: "", structuredResults: [{ content: [block("QUJD"), text("image_ref 1"), block("REVG"), text("image_ref 2")] }] },
  structured_block_of_another_kind: { logs: "", structuredResults: [{ content: [{ type: "resource_link", uri: "file:///x", name: "x", extra: { 2: "b", 1: "a" } }] }] },
};

const rows = Object.entries(runs).map(([name, run]) => ({
  kind: "run",
  name,
  run,
  answer: JSON.stringify(toMcpRunResult(run)),
  ...facts,
}));
const attempt = (work) => {
  try {
    return { value: work() };
  } catch (error) {
    return { throws: { name: error.name, message: error.message.split("\n")[0] } };
  }
};
const circle = { type: "text", text: "x" };
circle.self = circle;
for (const [name, run] of Object.entries({
  a_bigint_in_a_block: { logs: "", structuredResults: [{ content: [{ type: "text", text: "x", n: 1n }] }] },
  a_circle_in_a_block: { logs: "", structuredResults: [{ content: [circle] }] },
  not_a_number_in_the_meta: { logs: "", responseMeta: { n: NaN, u: undefined } },
})) {
  const answer = toMcpRunResult(run);
  rows.push({ kind: "not_json", name, when_written: attempt(() => JSON.stringify(answer)), ...facts });
}
writeFileSync(`${here}/node_repl_result_probe.out`, `${rows.map(asLine).join("\n")}\n`);
console.log(`${rows.length} rows, ${rows.filter((row) => row.kind === "run").length} of them runs`);
