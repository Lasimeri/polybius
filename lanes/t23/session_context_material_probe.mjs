// Rows of `buildSessionContextMaterial` (core, session-context/read-session-context.ts 55) from the
// compiled original. Pinned in crates/zc-core/src/session_context/read_session_context.rs.
// Run from the repository: HOME=$PWD/lanes/t23/scratch/home /usr/bin/node lanes/t23/session_context_material_probe.mjs
// Writes session_context_material_probe.out beside itself and prints one summary line. The error
// text of an invalid time is the engine's: node's own version is in the summary, 24.14.0 is not
// measured. A lone surrogate stands as U+FFFD, which is what a Rust string can hold in its place.
// Of the string so made, one longer than 900 UTF-16 units stands as its length in units and a
// hash: 32 bits, FNV-1a, start 0x811c9dc5, prime 0x01000193, ONE step for each UTF-16 unit (the
// whole unit is xored in, not its two bytes, and never the UTF-8 form).
// The budget's edges from both sides: a sum of 4000 and of 4001, one message of 4000 and of 4001,
// 200 and 201 units left for a cut.
import { writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

await import("./node_ts_hooks.mjs");
const DIST =new URL("../../../ref/ZCodium-build/apps/zcode-cli/packages/core/dist/", import.meta.url);
const { buildSessionContextMaterial } = await import(new URL("session-context/read-session-context.js", DIST).href);

const ascii = (text) => text.replace(/[^\x20-\x7e]/g, (unit) => "\\u" + unit.charCodeAt(0).toString(16).padStart(4, "0"));
const hash = (text) => {
  let value = 0x811c9dc5;
  for (let index = 0; index < text.length; index++) value = Math.imul(value ^ text.charCodeAt(index), 0x01000193) >>> 0;
  return value;
};
const show = (raw) => {
  const text = raw.toWellFormed();
  return text.length <= 900 ? text : { length: text.length, hash: hash(text) };
};

// A message of a case: r role, t time, v visibility, p parts [piece, repeats, copies]; the id is
// "m" and the place. A part with copies has its copy's number in front of its text.
const message = (spec, place) => {
  const id = `m${place}`;
  const parts = spec.p.flatMap(([piece, repeats, copies]) =>
    Array.from({ length: copies ?? 1 }, (_, copy) => (copies === undefined ? "" : `${copy} `) + piece.repeat(repeats)),
  ).map((text, at) => ({ id: `${id}-p${at}`, sessionID: "sess_a", messageID: id, type: "text", text }));
  const time = { created: spec.t ?? 1700000000000 + place * 1001 };
  const info = spec.r === "user"
    ? { id, sessionID: "sess_a", role: "user", time, agent: "build", ...(spec.v ? { visibility: spec.v } : {}) }
    : { id, sessionID: "sess_a", role: "assistant", time, parentID: "m0", mode: "build", agent: "build", path: { cwd: "/w", root: "/w" }, cost: 0, tokens: { input: 0, output: 0, reasoning: 0, cache: { read: 0, write: 0 } } };
  return { info, parts };
};
const SESSION = { id: "sess_a", title: "Fix the build", directory: "/w" };
const session = (spec) => ({ projectID: "p", taskType: "interactive", slug: "s", version: "1", time: { created: 1, updated: 1 }, ...SESSION, ...spec });
const BUDGETS = { NaN: Number.NaN, Infinity: Number.POSITIVE_INFINITY, "-Infinity": Number.NEGATIVE_INFINITY };
const build = (spec) => buildSessionContextMaterial({
  messages: spec.messages.map(message),
  query: spec.query,
  session: session(spec.session),
  strategy: spec.strategy,
  ...(spec.budget === undefined ? {} : { outputCharBudget: BUDGETS[spec.budget] ?? spec.budget }),
});

const references = (list) => list.map((one) => [one.messageId, one.index, one.role]);
const chunk = (one) => ({
  index: one.index, start: one.startMessageIndex, end: one.endMessageIndex, count: one.messageCount,
  content: show(one.content), searchText: show(one.searchText), score: String(one.score), references: references(one.references),
});
const rows = [];
const add = (name, spec) => {
  const full = { session: {}, strategy: "relevant", ...spec };
  let out;
  try {
    const got = build(full);
    out = {
      allContent: show(got.allContent), allContentChars: got.allContentChars, chunks: got.chunks.map(chunk),
      localContent: show(got.localContent), messageCount: got.messageCount, readableMessageCount: got.readableMessageCount,
      references: references(got.references), selectedChunks: got.selectedChunks.map((one) => one.index),
      selectedMessageCount: got.selectedMessageCount, truncated: got.truncated,
    };
  } catch (error) {
    out = { error: error.message };
  }
  rows.push({ name, ...full, out });
  return out;
};
const user = (...p) => ({ r: "user", p });
const assistant = (...p) => ({ r: "assistant", p });
const hidden = { r: "user", v: "model-only", p: [["hidden fix", 1]] };

// The empty session, the header's lines.
add("empty", { query: "q", messages: [] });
add("empty handoff with path", { query: "q", strategy: "handoff", session: { path: "sub" }, messages: [] });
add("empty path", { query: "", strategy: "topic", session: { path: "" }, messages: [] });
// What a message contributes.
add("parts", { query: "alpha", messages: [
  user(["Alpha one", 1], ["  \n", 1], ["beta", 1]), hidden, assistant(["", 1]), assistant(["same", 1], ["same", 1]),
  user(["x <system-reminder> alpha", 1]), { ...user(["shown", 1]), v: "user-visible" },
] });
add("invalid time", { query: "q", messages: [{ ...user(["a", 1]), t: 8640000000000001 }] });
add("last valid time", { query: "q", messages: [{ ...user(["a", 1]), t: 8640000000000000 }, { ...assistant(["b", 1]), t: -1 }] });
// Terms and scores.
const words = [user(["Fix the BUILD in src/main.rs", 1]), assistant(["fix fix fix fix fix fix fix", 1]), user(["aaaaa a", 1]), assistant(["nothing", 1])];
add("words", { query: "Fix the build", messages: words });
add("words topic", { query: "fix", strategy: "topic", messages: words });
add("trimmed query", { query: "\ufeff the build\n", messages: words });
add("next line is not trimmed", { query: "\u0085the build", messages: words });
add("overlap and short terms", { query: "aa a src/main.rs", messages: words });
add("blank query", { query: " \t ", messages: words });
add("no match keeps twelve", { query: "zzz", messages: Array.from({ length: 14 }, (_, at) => (at % 2 ? assistant : user)([`t${at}`, 1])) });
add("lower case of other scripts", { query: "\u0130X \u03a3\u03a3", messages: [user(["i\u0307x \u03c3\u03c2", 1]), assistant(["\u0130x \u03a3\u03a3", 1])] });
// Runs of Han script, as escapes: a run of four, a pair, one alone, mixed; then two characters
// above U+FFFF, whose middle term is a low and a high half.
const han = [
  user(["\u6d4b\u8bd5\u4ee3\u7801", 1]), assistant(["\u8bd5\u4ee3", 1]), user(["\u6d4b", 1]), assistant(["x\u4ee3\u7801y\u4ee3\u7801", 1]),
];
add("han run of four", { query: "\u6d4b\u8bd5\u4ee3\u7801", messages: han });
add("han run of three", { query: "\u8bd5\u4ee3\u7801", messages: han });
add("han pair", { query: "\u8bd5\u4ee3", messages: han });
add("han alone", { query: "\u6d4b", messages: han });
add("han mixed", { query: "fix\u4ee3\u7801!\u6d4b", messages: han });
const wide = [
  user(["\u{20000}\u{20001}", 1]), assistant(["\u{20000}\u{20003}", 1]), user(["\u{20003}\u{20001}", 1]), assistant(["\u{20003}", 1]),
];
add("wide han run of two", { query: "\u{20000}\u{20001}", messages: wide });
add("wide han alone", { query: "\u{20001}", messages: wide });

// Edges of the budget. `own` is the length of a one-part message's content without its text.
const probe = build({ session: {}, strategy: "handoff", query: "zzz", budget: 4000, messages: [user(["a", 10])] });
const own = probe.chunks[0].content.length - 10;
const header = probe.localContent.length - probe.chunks[0].content.length;
const header2 = build({ session: {}, strategy: "relevant", query: "zzz", budget: 4000, messages: [] }).localContent.length
  - "No readable transcript content was found in the target session.".length;
const of = (length, maker = user) => maker(["a", length - own - 2 - 2000], ["b", 2000]);
for (const strategy of ["handoff", "relevant"]) {
  for (const last of [2000, 2001]) {
    add(`${strategy} sum ${2000 + last} of 4000`, { query: "zzz", strategy, budget: 4000, messages: [user(["c", 100]), user(["a", 2000 - own]), user(["a", last - own])] });
  }
  add(`${strategy} first over budget`, { query: "zzz", strategy, budget: 4000, messages: [user(["c", 100]), of(4500)] });
  for (const length of [4000, 4001]) add(`${strategy} one of ${length}`, { query: "zzz", strategy, budget: 4000, messages: [user(["c", 100]), of(length)] });
}
// What is left for the second message: 201 units are cut to, 200 are dropped, and a fit.
for (const left of [200, 201]) {
  add(`relevant left ${left}`, { query: "zzz", budget: 4000, messages: [of(4000 - header2 - left), user(["c", 2000])] });
}
add("relevant exact fit", { query: "zzz", budget: 4000, messages: [of(4000 - header2 - 7 - 1000), user(["c", 1000 - own])] });
// A cut inside a character of two units, and one between two.
for (const shift of [0, 1]) {
  add(`cut at a pair, shift ${shift}`, { query: "zzz", budget: 4000, messages: [of(4000 - header2 - 500 - shift), user(["\u{20000}", 400])] });
}
// The clamp.
const long = Array.from({ length: 20 }, (_, at) => (at % 2 ? assistant : user)([`${at % 10}`, 2900]));
for (const budget of [undefined, 3999, -5, 4000.9, 5000.5, 48000.5, 60000, "NaN", "Infinity", "-Infinity"]) {
  add(`budget ${budget}`, { query: "zzz", strategy: "handoff", messages: long, ...(budget === undefined ? {} : { budget }) });
}
add("relevant long", { query: "3333", messages: long });

// Chunks: seven of one message each; the last has no match and is taken all the same.
const big = (piece, maker = user) => maker([piece, 2900, 9]);
const seven = ["a", "b", "needle ", "needle a", "e", "needle", "g"].map((piece) => maker7(piece));
function maker7(piece) { return user([piece.slice(0, 8), Math.floor(2900 / piece.length), 9]); }
add("seven chunks relevant", { query: "needle", messages: seven });
add("seven chunks handoff", { query: "needle", strategy: "handoff", messages: seven });
add("five chunks", { query: "needle", messages: seven.slice(0, 5) });
// A tie: the sum of two small indexes is, as a double, the third index's score, so the later chunk
// is the fourth of the four best. The places between are model-only messages.
let tie;
for (let a = 1; a < 9 && !tie; a++) for (let b = a + 1; b < 10 && !tie; b++) if (0 + a / 10000 + b / 10000 === 0 + (a + b) / 10000) tie = [a, b, a + b];
const places = [0, ...tie, tie[2] + 1, tie[2] + 2, tie[2] + 3];
const tied = Array.from({ length: places.at(-1) + 1 }, () => hidden);
for (const place of places) tied[place] = place === tie[0] || place === tie[1] ? user(["h", 2600, 5]) : big("w");
const tiedOut = add("a tie goes to the later chunk", { query: "zzz", messages: tied });

const record = rows.map((row) => ascii(JSON.stringify(row))).join("\n") + "\n";
const facts = /home|1TB|NVMe|file:/.test(record);
writeFileSync(fileURLToPath(new URL("session_context_material_probe.out", import.meta.url)), record);
console.log(JSON.stringify({
  node: process.version, rows: rows.length, bytes: record.length, facts, errors: rows.filter((row) => row.out.error).length,
  own, header, header2, tie, tieScores: tiedOut.chunks.map((one) => one.score), tieSelected: tiedOut.selectedChunks,
}));
