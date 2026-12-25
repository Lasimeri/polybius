// Rows of the original for packages/shared/src/{workspaceFileEntriesCodec,workspaceFileSearch}.ts
// and packages/services/src/file/workspaceFileSearch.ts.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/file_search_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/file_search_probe.mjs record
//
// No file is opened; every path is invented. A limit that JSON cannot hold is written as a text.
import { existsSync, writeFileSync } from "node:fs";

await import("../t23/node_ts_hooks.mjs");
const BUILD = "/path/to/polybius-dev/ref/ZCodium-build/packages";
const rows = [{ kind: "meta", node: process.version }];
const out = new URL("./file_search_probe.out", import.meta.url);
const codec = await import(`${BUILD}/shared/src/workspaceFileEntriesCodec.ts`);
const search = await import(`${BUILD}/shared/src/workspaceFileSearch.ts`);
const host = await import(`${BUILD}/services/src/file/workspaceFileSearch.ts`);

rows.push({ kind: "constant", chunk: codec.WORKSPACE_FILE_ENTRIES_CHUNK_SIZE, cap: search.WORKSPACE_FILE_SEARCH_DISPLAY_CAP });

// The codec.
const entry = (relativePath, type = "file") => ({ name: relativePath.split("/").at(-1), path: `/r/${relativePath}`, relativePath, type });
for (const paths of [[], ["a"], ["a/b.ts", "a"], ["t\tb", "n\nb", "b\\b", "\\t", "\\\\n", "r\rb"], ["", "\u00e4/\u{10400}"]]) {
  const entries = paths.map((path, at) => entry(path, at % 2 ? "directory" : "file"));
  rows.push({ kind: "pack", entries, answer: codec.packWorkspaceFileEntries(entries) });
}
const PACKED = "file\ta/b.ts\ndirectory\ta\nfile\tc";
for (const [packed, root] of [
  ["", "/r"], [PACKED, "/r"], [PACKED, "/r/"], [PACKED, ""], [PACKED, "C:\\w"], [PACKED, "C:\\w\\"], [PACKED, "C:\\w/"], [PACKED, "C:/w"],
  ["\n\nfile\ta\n", "/r"], ["no tab\nfile\ta", "/r"], ["link\ta\n\tb\nDirectory\tc\nfile\t", "/r"], ["file\ta\tb", "/r"], ["file\ta/\nfile\t/b\nfile\ta//b", "/r"],
  ["file\tt\\tb\nfile\tn\\nb\nfile\tb\\\\b\nfile\t\\\\t\nfile\t\\\\\\n", "/r"], ["file\tx\\qy\nfile\tend\\\nfile\t\\\\\\", "/r"],
  ["file\ta\\\rb\nfile\ta\\\u2028b\nfile\ta\\\u2029b\nfile\ta\\\u0085b", "/r"], ["file\ta\\\u{10400}b\nfile\t\u00e4/\u{10400}", "/r"], ["file\ta\\nb/c\\td", "C:\\w"], ["file\ta\r\nfile\tb", "/r"],
]) rows.push({ kind: "unpack", packed, root, answer: codec.unpackWorkspaceFileEntries(packed, root) });

// The scores.
for (const query of ["", " ", "\t\n", "\ufeff\u00a0", "\u0085", "a", " a "]) rows.push({ kind: "has-query", query, answer: search.hasWorkspaceFileSearchQuery(query) });
const TEXTS = [
  "", "  ", "abc", " ABC ", "xabc", "a-b-c", "aabbcc", "cba", "abcabc", "\u00c4bc", "x\u00c4bc", "\u{10400}abc", "a\u{10400}b\u{10400}c", "\u{10400}\u{10400}",
  "I\u0307x", "\u0130x", "\u03a3\u03a3", "a \u03a3", "\ufeffabc\u00a0", "\u0085abc", "stra\u00dfe", "\u212ab",
];
const QUERIES = ["", " ", "abc", " AbC ", "a", "c", "ac", "aa", "abcd", "\u00e4", "\u00e4c", "\u{10428}", "\u{10428}c", "\u{10428}\u{10428}", "i\u0307", "\u0130", "\u03c3", "\u03c2", "ss", "k", "bca"];
for (const text of TEXTS) rows.push({ kind: "score", text, queries: QUERIES, answers: QUERIES.map((query) => search.scoreWorkspaceFileFuzzyMatch(text, query)) });

// The candidates.
const LIST = [
  entry("src/index.ts"), entry("src", "directory"), entry("src/main/index.ts"), entry("docs/index.md"), entry("node_modules/x/index.js"), entry("docs", "directory"),
  entry("README.md"), entry(" spaced /In Dex.TXT "), entry("a/i/n/d/e/x"), entry("\u00c4/\u{10400}index"), entry("src/index.ts"), entry("index", "directory"),
  { name: "other", path: "/else/where/index", relativePath: "zz", type: "file" }, { name: "", path: "", relativePath: "", type: "file" },
];
const candidates = search.mapWorkspaceFileEntriesToSearchCandidates(LIST);
rows.push({ kind: "map", entries: LIST, answer: candidates });
const WORDS = ["", " ", "index", " INDEX ", "src", "src/i", "/r/", "idx", "else", "md", "zz", "xyz", "\u{10428}", "\u00e4", "s", "e"];
for (const query of WORDS) rows.push({ kind: "candidate-score", query, answers: candidates.map((it) => search.getWorkspaceFileSearchCandidateScore(it, query)) });
const written = (limit) => (limit === undefined || Number.isFinite(limit) ? limit : String(limit));
for (const query of ["", " index ", "s", "xyz"]) {
  for (const limit of [undefined, 0, 1, 2, 3, 1.5, 0.5, 2.5, 5, -1, -0.5, 1000, NaN, Infinity, -Infinity]) {
    for (const requireQuery of [undefined, true]) {
      if (requireQuery && limit !== 3) continue;
      const answer = search.filterWorkspaceFileSearchCandidates(candidates, query, { limit, requireQuery }).map((it) => candidates.indexOf(it));
      rows.push({ kind: "filter", query, limit: written(limit), requireQuery, answer });
    }
  }
}
rows.push({ kind: "filter", query: "s", answer: search.filterWorkspaceFileSearchCandidates(candidates, "s").map((it) => candidates.indexOf(it)) });

// The host. Entry `at` of a list: a directory at every seventh place, a name from three counters.
const nth = (at) => entry(`d${at % 13}/${"ab c".repeat(at % 5)}f${(at * 7919) % 4001}${at % 11 === 0 ? "\u00e4\n" : ""}.ts`, at % 7 === 0 ? "directory" : "file");
const sum = (texts) => {
  // FNV-1a over the UTF-8 bytes of every text and a zero byte behind it, 32 bits.
  let hash = 0x811c9dc5;
  for (const text of texts) for (const byte of [...new TextEncoder().encode(text), 0]) hash = Math.imul(hash ^ byte, 0x01000193) >>> 0;
  return hash;
};
for (const count of [0, 1, 3000, 12_000]) {
  const entries = Array.from({ length: count }, (_, at) => nth(at));
  const packed = codec.packWorkspaceFileEntries(entries);
  const made = await host.buildHostFileSearchCandidates(packed, "/r");
  const whole = search.mapWorkspaceFileEntriesToSearchCandidates(entries);
  rows.push({ kind: "build", count, units: packed.length, made: made.length, asOneBatch: JSON.stringify(made) === JSON.stringify(whole), hash: sum(made.flatMap((it) => [it.id, it.name, it.path, it.lowercasePath, it.type])) });
  if (count < 3000) continue;
  for (const query of ["", "f12", "ABF3", "\u00c4", "d1/", "zzz"]) {
    for (const limit of [0, 1, 1.5, 20, 1000, Infinity]) {
      const answer = await host.searchHostFileCandidates(made, query, limit);
      rows.push({ kind: "search", count, query, limit: written(limit), found: answer.length, first: answer.slice(0, 3), hash: sum(answer.flatMap((it) => [it.name, it.path, it.relativePath, it.type])) });
    }
  }
}

const ascii = (row) => JSON.stringify(row).replace(/[^\x20-\x7e]/g, (it) => `\\u${it.charCodeAt(0).toString(16).padStart(4, "0")}`);
if (process.argv[2] === "small") {
  for (const kind of new Set(rows.map((it) => it.kind))) {
    const all = rows.filter((it) => it.kind === kind);
    console.log(kind, all.length, ascii(all[Math.min(3, all.length - 1)]).slice(0, 420));
  }
  console.log("lone surrogates:", rows.filter((it) => !JSON.stringify(it).isWellFormed() || /\\ud[89a-f]/.test(JSON.stringify(it))).length);
  console.log("rows that name the machine:", rows.filter((it) => /media|NVMe|home/.test(JSON.stringify(it))).length, "with a banned dash:", rows.filter((it) => /[\u2013\u2014]/.test(JSON.stringify(it))).length);
} else if (process.argv[2] === "record" && !existsSync(out)) {
  writeFileSync(out, `${rows.map(ascii).join("\n")}\n`);
  console.log(`${rows.length} rows`);
} else {
  console.log("nothing written: say small or record, and a record is written once");
}
