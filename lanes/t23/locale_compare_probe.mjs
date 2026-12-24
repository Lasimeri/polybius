// Lane t23 run 22: the order of `localeCompare` and `Intl.Collator` under real NODE (not bun, which has
// collation data of its own). One JSON object per line, ASCII, by `kind`:
//   about    the versions of the data; the ranges of code points asked about
//   order    every assigned point of the ranges, sorted by the default comparer. Before each point the
//            strongest thing in which it differs from the one before: "<" base letter, ";" accent,
//            "," case, "." variant only, "=" nothing (then by code point)
//   han      the ideographs U+4E00 to U+9FFF in order, as runs first-last
//   hangul   the number of syllables U+AC00 to U+D7A3 that are not behind the one before (0)
//   nfd      point=its canonical decomposition; places: the marks that change places, group by group
//   weights  what locale_compare_weights.mjs found by asking the comparer: point=p.s.t+p.s.t...
//            (its header explains p, s and t); contraction: the pairs with a rank of their own;
//            hanform: point=the ideograph it is another form of
//   pair     two texts, signs = [base, accent, case, variant, numeric+base, numeric+variant]
//   sort     names, the options, the stable sort of them; sign -1: the call is right.localeCompare(left)
//   locale   the comparer under another LC_ALL, or with a locale handed in: is its order the recorded one
//   listing  the 17 cases of listing_names_probe.out under node; bun: whether bun gave the same
// The random pairs come from a generator with a fixed start. The probe deletes nothing.
// Run: HOME=$PWD/lanes/t23/scratch/home LC_ALL=en_US.UTF-8 /usr/bin/node lanes/t23/locale_compare_probe.mjs
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import { dirname, join } from "node:path";
import "./node_ts_hooks.mjs";
import { HAN, HANGUL, RANGES, collators, derive, model, numbers } from "./locale_compare_weights.mjs";

const hex = (text) => [...text].map((it) => it.codePointAt(0).toString(16).toUpperCase().padStart(4, "0")).join(" ");
const code = (at) => at.toString(16).toUpperCase().padStart(4, "0");
const allPoints = () => {
  const points = [];
  for (const [from, to] of [...RANGES, HAN])
    for (let at = from; at <= to; at += 1) if (!/\p{Cn}/u.test(String.fromCodePoint(at))) points.push(String.fromCodePoint(at));
  return points;
};
// One number for the whole order: equal numbers mean the same order and the same ties.
const signature = (compare) => {
  const points = allPoints().sort((left, right) => compare(left, right) || left.codePointAt(0) - right.codePointAt(0));
  let sum = 0;
  points.forEach((text, index) => {
    const tie = index > 0 && compare(points[index - 1], text) === 0 ? 1 : 0;
    sum = (Math.imul(sum, 31) + text.codePointAt(0) * 2 + tie) >>> 0;
  });
  return sum;
};
if (process.argv[2] === "signature") {
  console.log(JSON.stringify([new Intl.Collator().resolvedOptions().locale, signature((left, right) => left.localeCompare(right))]));
  process.exit(0);
}
if (new Intl.Collator().resolvedOptions().locale !== "en-US") throw new Error("run with LC_ALL=en_US.UTF-8");

const rows = [];
const say = (row) =>
  rows.push(JSON.stringify(row).replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`));
const inParts = (kind, list, size = 100) => {
  for (let at = 0; at < list.length; at += size) say({ kind, items: list.slice(at, at + size).join(" ") });
};
const by = collators(undefined);
const found = derive(by);
const compare = model(found);
say({ kind: "about", unicode: process.versions.unicode, cldr: process.versions.cldr, icu: process.versions.icu,
  ranges: [...RANGES, HAN, HANGUL].map(([from, to]) => `${code(from)}-${code(to)}`) });

const sorted = [...found.points].sort((left, right) => by.variant.compare(left, right) || left.codePointAt(0) - right.codePointAt(0));
const relation = (left, right) =>
  by.base.compare(left, right) ? "<" : by.accent.compare(left, right) ? ";" : by.case.compare(left, right) ? "," : by.variant.compare(left, right) ? "." : "=";
inParts("order", sorted.map((text, index) => (index ? relation(sorted[index - 1], text) : "<") + hex(text)));
inParts("han", found.runs.map(([from, to]) => (from === to ? code(from) : `${code(from)}-${code(to)}`)), 200);
let wrong = 0;
for (let at = HANGUL[0]; at < HANGUL[1]; at += 1) if (by.base.compare(String.fromCharCode(at), String.fromCharCode(at + 1)) >= 0) wrong += 1;
say({ kind: "hangul", wrong });
inParts("nfd", [...found.nfd].map(([text, parts]) => `${hex(text)}=${hex(parts).replaceAll(" ", "+")}`));
found.places.forEach((group) => say({ kind: "places", items: group.map(hex).join(" ") }));
inParts("weights", [...found.weights].sort(([left], [right]) => left.codePointAt(0) - right.codePointAt(0))
  .filter(([text]) => !found.formsOfHan.some(([own]) => own === text))
  .map(([text, list]) => `${hex(text)}=${list.map((it) => `${it.p}.${it.s}.${it.t * 8}`).join("+")}`));
say({ kind: "contraction", items: found.contractions.map(hex).join(" ") });
say({ kind: "hanform", items: found.formsOfHan.map(([text, own]) => `${hex(text)}=${hex(own)}`).join(" ") });

let differences = 0;
const pair = (set, left, right) => {
  const signs = ["base", "accent", "case", "variant", "numericBase", "numericVariant"].map((name) => Math.sign(by[name].compare(left, right)));
  const calls = [left.localeCompare(right, undefined, { sensitivity: "base" }), left.localeCompare(right, "en"), left.localeCompare(right),
    left.localeCompare(right, undefined, { numeric: true, sensitivity: "base" })].map(Math.sign);
  if (calls.join() !== [signs[0], signs[3], signs[3], signs[4]].join()) throw new Error(`the call and the collator differ: ${hex(left)}`);
  const own = [compare(left, right, 1), compare(left, right, 2), signs[2], compare(left, right, 3), compare(left, right, 1, true), compare(left, right, 3, true)];
  if (own.join() !== signs.join()) differences += 1;
  say({ kind: "pair", set, left, right, signs });
};
const HAND = {
  prefix: [["", ""], ["", "a"], ["", "\u200b"], ["a", "ab"], ["ab", "abc"], ["a", "a "], ["a", "a-b"], ["ab", "a-b"], ["a.md", "a-b.md"], ["a", "A"], ["ab", "Aa"], ["readme", "README.md"]],
  levels: [["a", "\u00e1"], ["\u00e1b", "ac"], ["ab", "\u00e1a"], ["Ab", "a\u0301b"], ["AB", "a\u0301b"], ["aB", "Ab"], ["cot\u00e9", "c\u00f4te"], ["\u00e1A", "a\u00c1"], ["resume", "R\u00e9sum\u00e9"], ["Zoo", "apple"]],
  two: [["\u00df", "ss"], ["\u00df", "st"], ["\u00df", "sr"], ["stra\u00dfe", "strasse"], ["stra\u00dfe", "STRASSE"], ["\u1e9e", "SS"], ["\u00e6", "ae"], ["\u00e6", "af"], ["\u0153", "oe"], ["\u0133", "ij"], ["\u0132", "IJ"], ["\u01c4", "\u01c5"], ["\u01c6", "dz"], ["\u2026", "..."], ["\u2116", "No"], ["\u00bd", "1"]],
  ignored: [["a\u0001b", "ab"], ["a\u00adb", "ab"], ["a\u200bb", "ab"], ["a\u200db", "ab"], ["\u2060a", "a"], ["\u0000", ""], ["a\tb", "ab"], ["a\nb", "a b"], ["\u200bb", "a"], ["a\u007fc", "ab"]],
  marks: [["\u00e9", "e\u0301"], ["\u1ea5", "a\u0302\u0301"], ["a\u0323\u0301", "a\u0301\u0323"], ["a\u0301\u0302", "a\u0302\u0301"], ["\u0439", "\u0438\u0306"], ["\u0438\u0323\u0306", "\u0439"], ["\u0438\u0301\u0306", "\u0439"], ["\u0438\u200b\u0306", "\u0439"], ["\u0439", "\u043a"], ["\u0623", "\u0627\u0654"], ["\u0301", ""], ["\u0301a", "a"], ["\u00f8", "o\u0338"], ["\u0142", "l"], ["\u0111", "e"], ["\uac00", "\u1100\u1161"]],
  numbers: [["a2", "a10"], ["a02", "a2"], ["a002", "a02"], ["1.9.0", "1.10.0"], ["1.0.0", "1.0"], ["0", "00"], ["0", ""], ["9", "a"], ["10", "9a"], ["1.2.3-beta", "1.2.3"], ["v1", "V01"], ["\u0661\u0660", "9"], ["\uff11\uff10", "9"], ["\u00b2", "10"], ["1\u03012", "12"], ["1 000", "1000"], ["123456789012345678901234567890", "123456789012345678901234567891"], ["99999999999999999999", "100000000000000000000"], ["-1", "1"], ["1_0", "10"]],
  names: [["a_b", "a-b"], ["a-b", "a.b"], ["a.b", "a+b"], ["a b", "a_b"], ["src/a.ts", "src/a/b.ts"], ["src/ab", "src/a/b"], ["src\\a", "src/a"], ["[id].ts", "(id).ts"], ["#a", "@a"], ["~a", "$a"], [".git", "_git"], ["\u4e2d", "\u0431"], ["\u4e2d\u6587", "\u4e2d\u56fd"], ["\u3042", "\u30a2"], ["\u304b", "\u304c"], ["\uac00", "\u3042"], ["\u0661", "1"], ["\u20ac", "$"], ["\u2122", "TM"]],
};
for (const [set, list] of Object.entries(HAND)) for (const [left, right] of list) pair(set, left, right);
const random = numbers(20261223);
const next = (limit) => random.next().value % limit;
const pick = (list) => list[next(list.length)];
const text = (pool, most) => Array.from({ length: 1 + next(most) }, () => pick(pool)).join("");
const between = ([from, to]) => String.fromCharCode(from + next(to - from + 1));
const any = () => [pick(found.points), between(HAN), between(HANGUL)][next(3)];
const small = [..."aAeEoOsS1- _.", "\u0301", "\u0308", "\u0323", "\u00df", "\u00f8", "\u00e6", "\u0132", "\u00e9", "\uff41", "\u00aa", "\u200b", "\u0438", "\u0306", "\u0627", "\u0654"];
const withMarks = [...small, ...found.marks];
const digits = [..."0012a.-9", "\u0661", "\uff12", "\u00b2", "\u00bd", "\u0301", "\u200b"];
const plain = [..."abcdeABCDE0123456789-_. /@+"];
const groups = found.classes.filter((it) => it.length > 1);
const RANDOM = {
  "random points": () => [pick(found.points), pick(found.points)],
  "random texts": () => [any() + any() + any(), any() + any()],
  "random one start": () => { const own = any(); return [own + between(HAN), own + between(HAN)]; },
  "random close": () => {
    const points = [...text(small, 5)];
    const other = [...points];
    other.splice(next(points.length), 1, pick(small));
    return [points.join(""), other.join("")];
  },
  "random marks": () => [text(withMarks, 5), text(withMarks, 5)],
  "random forms": () => { const own = pick(groups); return [pick(own) + text(small, 2), pick(own) + text(small, 2)]; },
  "random numbers": () => [text(digits, 6), text(digits, 6)],
  "random names": () => { const own = text(plain, 4); return [own + text(plain, 4), own + text(plain, 4)]; },
};
for (const [set, make] of Object.entries(RANDOM)) for (let at = 0; at < 250; at += 1) pair(set, ...make());

const sort = (names, options, sign) => say({ kind: "sort", options, sign, names,
  out: [...names].sort((left, right) => (sign === 1 ? left.localeCompare(right, undefined, options) : right.localeCompare(left, undefined, options))) });
sort(["caf\u00e9", "cafe\u0301", "a\u200bb", "ab", "ac", "a\u0001c"], {}, 1);
sort(["cafe\u0301", "caf\u00e9", "ab", "a\u200bb", "a\u0001c", "ac"], {}, 1);
sort(["1.0.0", "1.10.0", "1.9.0", "1.09.0", "1.0.0-beta", "01.0.0", "V2", "v2", "v10"], { numeric: true, sensitivity: "base" }, -1);
sort(["b", "B", "a", "A", "\u00e1", "a"], { sensitivity: "base" }, 1);

const own = signature((left, right) => left.localeCompare(right));
for (const setting of ["C", "en_US.UTF-8", "sv_SE.UTF-8"]) {
  const [resolved, other] = JSON.parse(execFileSync(process.execPath, [process.argv[1], "signature"], { env: { HOME: process.env.HOME, LC_ALL: setting }, encoding: "utf8" }));
  say({ kind: "locale", setting, resolved, same: other === own });
}
for (const handed of ["en", "en-US", "zh-CN", "fa"])
  say({ kind: "locale", handed, resolved: new Intl.Collator(handed).resolvedOptions().locale, same: signature((left, right) => left.localeCompare(right, handed)) === own });

const PACKAGES = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const PLACE = "/path/to/polybius-dev/target/t23/probe-scratch/listing-names-1"; // Made by listing_names_probe.ts.
const { createNodeFileSystemAdapter } = await import(`${PACKAGES}/adapters/dist/fs/index.js`);
const { createNodeWorkflowDefinitionStore } = await import(`${PACKAGES}/adapters/dist/workflow/index.js`);
const { createPopplerPdfDocumentAdapter } = await import(`${PACKAGES}/adapters/dist/pdf/index.js`);
const { loadZCodeAgentProfiles } = await import(`${PACKAGES}/bootstrap/dist/subagents.js`);
const adapter = createNodeFileSystemAdapter({});
const SITES = {
  list: async (root) => (await adapter.listDirectory({ path: root })).entries.map((entry) => entry.name),
  search: async (root) => (await adapter.searchFiles({ path: root, pattern: "**" })).files.map((path) => path.slice(root.length + 1)),
  profile: async (root) =>
    (await loadZCodeAgentProfiles({ storageRoot: root, workingDirectory: join(root, "work") })).profiles.map((it) => it.path.slice(`${root}/agents/`.length, -3)),
  workflow: async (root) => {
    const read = [];
    const store = createNodeWorkflowDefinitionStore({ definitionsDir: root });
    const reads = store.readDefinition.bind(store);
    store.readDefinition = async (id) => { read.push(id); return reads(id).catch(() => null); };
    await store.listDefinitions();
    return read;
  },
  pdf: async (root, pages) => {
    const done = { status: "completed", exitCode: 0, stdout: { text: "" }, stderr: { text: "" } };
    const pdf = createPopplerPdfDocumentAdapter({ tempRoot: root, executionPort: { run: async ({ command }) => {
      if (command.args.length > 1) for (const page of pages) fs.writeFileSync(join(dirname(command.args.at(-1)), page), page);
      return done;
    } } });
    return (await pdf.renderPages({ filePath: "/x.pdf", firstPage: 1, lastPage: 10 })).map((page) => [page.pageNumber, new TextDecoder().decode(page.data)]);
  },
};
let bunDiffers = 0;
for (const line of fs.readFileSync("lanes/t23/listing_names_probe.out", "utf8").trim().split("\n")) {
  const { site, case: name, names, out } = JSON.parse(line);
  const folder = { list: `tree-${name}`, search: `tree-${name}`, profile: `profile-${name}` }[site] ?? site;
  const answer = await SITES[site](join(PLACE, folder), names);
  const same = JSON.stringify(answer) === JSON.stringify(out);
  if (!same) bunDiffers += 1;
  say({ kind: "listing", site, case: name, names, out: answer, bun: same });
}
fs.writeFileSync("lanes/t23/locale_compare_probe.out", `${rows.join("\n")}\n`);
console.log(`${rows.length} rows, ${rows.join("\n").length} characters; the model differs in ${differences} pairs; bun differs in ${bunDiffers} of 17 listings`);
process.exit(0);
