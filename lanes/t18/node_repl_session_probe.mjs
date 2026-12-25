// Lane t18, step 4, part 4: two questions to the ORIGINAL's host under node.
// `misfit`: what the client receives when a structured result passes the session's check at the call and then no
// longer fits (its content or a block is changed after it), or when it passes the check and is no block of MCP.
// `second`: what a second call on the same host sees of what the first call left behind.
// `answer` is the message on the wire, `client_throws` what the original's client library throws for it.
// The original pins node 24.14.0; that version is NOT measured. No path in a row (SCRATCH, ORIGINAL, PROJECT).
//
// Run: HOME=$PWD/lanes/t18/scratch/home /usr/bin/node lanes/t18/node_repl_session_probe.mjs one|record
import { writeFileSync } from "node:fs";
import { asLine, guard } from "./browser_script.mjs";
import { originalHost } from "./node_repl_host_client.mjs";

const { here } = guard("node_repl_session_probe");
const { call, masked, hostVersion } = await originalHost("node_repl_session");
const after = (change) =>
  `const r = { content: [{ type: "text", text: "first" }, { type: "text", text: "second" }] }; nodeRepl.emitStructuredResult(r); ${change}`;
const given = (result) => `nodeRepl.emitStructuredResult(${result}); undefined`;
const TEXT = '[{ type: "text", text: "t" }]';
const misfit = {
  content_a_text: after('r.content = "abc"; undefined'),
  content_null: after("r.content = null; undefined"),
  content_deleted: after("delete r.content; undefined"),
  content_a_block: after('r.content = { type: "text", text: "alone" }; undefined'),
  content_empty: after("r.content = []; undefined"),
  block_null: after("r.content[1] = null; undefined"),
  block_a_list: after("r.content[1] = [1]; undefined"),
  block_a_text_behind_a_log: after('r.content[1] = "abc"; console.log("log"); undefined'),
  content_null_before_a_throw: after('r.content = null; throw new Error("own")'),
  type_unknown: given('{ content: [{ type: "x" }] }'),
  text_without_its_text: given('{ content: [{ type: "text" }] }'),
  is_error_a_text: given(`{ content: ${TEXT}, isError: "yes" }`),
  structured_content_a_list: given(`{ content: ${TEXT}, structuredContent: [1] }`),
  structured_content_null: given(`{ content: ${TEXT}, structuredContent: null }`),
  meta_a_text: given(`{ content: ${TEXT}, _meta: "ab" }`),
};
const SEEN = "JSON.stringify([typeof kept, typeof declared, typeof made, typeof classy, globalThis.kept ?? null, require('node:fs').mark ?? null, Object.hasOwn(Array, 'mark'), JSON.stringify(nodeRepl.requestMeta) === '{}'])";
const LEAVES = "globalThis.kept = 1; const declared = 2; function made() {} class classy {} require('node:fs').mark = 3; Array.mark = 4;";
const second = {
  after_a_value: [`${LEAVES} ${SEEN}`, SEEN],
  after_a_throw: [`${LEAVES} throw new Error("own")`, SEEN],
};
const rows = [];
const wanted = (name) => process.argv[2] === "record" || ["content_null", "content_a_text", "after_a_value"].includes(name);
const facts = { runtime: "node", runtime_version: process.versions.node, host_version: hostVersion, not_measured: "node 24.14.0" };
for (const [name, code] of Object.entries(misfit)) {
  if (!wanted(name)) continue;
  const { pid: _pid, ...seen } = await call(code);
  rows.push(masked(asLine({ kind: "misfit", name, code, ...seen, ...facts })));
}
for (const [name, [code, then]] of Object.entries(second)) {
  if (!wanted(name)) continue;
  const { pid: _pid, ...seen } = await call(code, { next: [then] });
  rows.push(masked(asLine({ kind: "second", name, code, then, ...seen, ...facts })));
}
if (process.argv[2] === "record") {
  writeFileSync(`${here}/node_repl_session_probe.out`, `${rows.join("\n")}\n`);
  console.log(`${rows.length} rows written`);
} else {
  for (const row of rows) {
    const { name, answer, client_throws, next } = JSON.parse(row);
    const short = (it) => it?.result?.content ?? it?.error;
    console.log(asLine([name, short(answer), client_throws?.slice(0, 60), next?.map((it) => short(it.answer))]).slice(0, 700));
  }
}
process.exit(0);
