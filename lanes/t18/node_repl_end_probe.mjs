// Lane t18, step 4: up to which turn of microtasks after the code's own end the ORIGINAL's host, under node,
// still hears the code: a log, a meta, a structured result, an image, and what the text of the value and the
// fields of a thrown error show. Each code starts a chain of eight microtasks with its last statement; the
// links are numbered. `half_a_pair` is a text with one half of a surrogate pair, as log, value and meta.
// The original pins node 24.14.0; that version is NOT measured. No path in a row (SCRATCH, ORIGINAL, PROJECT).
//
// Run: HOME=$PWD/lanes/t18/scratch/home /usr/bin/node lanes/t18/node_repl_end_probe.mjs one|record
import { writeFileSync } from "node:fs";
import { asLine, guard } from "./browser_script.mjs";
import { originalHost } from "./node_repl_host_client.mjs";

const { here } = guard("node_repl_end_probe");
const { call, masked, hostVersion } = await originalHost("node_repl_end");
const chain = (link) => `let p = Promise.resolve(); for (let i = 1; i <= 8; i += 1) p = p.then(() => { ${link} }); `;
const codes = {
  log: `${chain("console.log(String(i));")}return "end"`,
  log_after_a_throw: `${chain("console.log(String(i));")}throw new Error("end")`,
  meta: `${chain('nodeRepl.setResponseMeta({ ["k" + i]: i });')}return "end"`,
  meta_after_a_throw: `${chain('nodeRepl.setResponseMeta({ ["k" + i]: i });')}throw new Error("end")`,
  result: `${chain('nodeRepl.emitStructuredResult({ content: [{ type: "text", text: String(i) }] });')}return "end"`,
  image: `${chain('nodeRepl.emitImage({ base64: "AAA" + i });')}return "end"`,
  text_of_the_value: `const o = { v: 0 }; ${chain("o.v = i;")}return o`,
  fields_of_the_error: `const e = new Error("0"); ${chain("e.message = String(i);")}throw e`,
  value_of_a_meta_after_a_throw: `const d = { v: 0 }; nodeRepl.setResponseMeta({ d }); ${chain("d.v = i;")}throw new Error("end")`,
  half_a_pair: 'console.log("a\\ud800b"); nodeRepl.setResponseMeta({ v: "a\\udc00b" }); return "c\\ud83dd"',
};
const small = ["log", "half_a_pair"];
const rows = [];
for (const [name, code] of Object.entries(codes)) {
  if (process.argv[2] !== "record" && !small.includes(name)) continue;
  const { answer, stderr } = await call(code);
  rows.push(
    masked(
      asLine({
        name,
        code,
        // Strict parsers refuse half a pair: that answer stands in the record as text.
        ...(name === "half_a_pair" ? { answer_text: asLine(answer) } : { answer }),
        ...(stderr ? { stderr } : {}),
        runtime: "node",
        runtime_version: process.versions.node,
        host_version: hostVersion,
        not_measured: "node 24.14.0",
      }),
    ),
  );
}
if (process.argv[2] === "record") {
  writeFileSync(`${here}/node_repl_end_probe.out`, `${rows.join("\n")}\n`);
  console.log(`${rows.length} rows written`);
} else {
  for (const row of rows) {
    const { name, answer } = JSON.parse(row);
    console.log(asLine([name, answer.result?.content, answer.result?._meta]).slice(0, 400));
  }
}
process.exit(0);
