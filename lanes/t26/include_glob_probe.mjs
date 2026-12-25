// Rows of node's own `glob` of node:fs/promises, as an Include of position 111 asks it: an absolute
// pattern, no options. node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/include_glob_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/include_glob_probe.mjs record
//
// The probe makes one small tree of empty files with invented names, once, and uses it again. Its
// root is written as SCRATCH; no pattern leaves it and nothing is deleted. The order in which a
// directory lists its names belongs to its file system: a row holds the matches sorted, and for
// matches of one directory whether node gave them in that directory's own order (`listed`).
import { existsSync, mkdirSync, readdirSync, writeFileSync } from "node:fs";
import { glob } from "node:fs/promises";
import { dirname } from "node:path";
import { fileURLToPath } from "node:url";

const out = fileURLToPath(new URL("./include_glob_probe.out", import.meta.url));
const taken = existsSync(out);
const SCRATCH = "/path/to/polybius-dev/target/t26/probe-scratch/include-glob";
const FILES = [
  "one", "two", "three", "a", "b", "ab", "abc", "A", "a.conf", "b.conf", ".hidden", ".hidden.conf", "a b", "a-b", "a]b", "{x,y}", "x", "y", "1", "2", "10", "#c", "!n", "\u00e9", "a\ud834\udd1eb",
  "config.d/10-one", "config.d/20-two", "config.d/.off", "config.d/deep/30-three", "config.d/deep/er/40-four", ".dots/inside", ".dots/.both", "empty.d/keep/x",
];
for (const file of FILES) {
  const path = `${SCRATCH}/${file}`;
  mkdirSync(dirname(path), { recursive: true });
  if (!existsSync(path)) writeFileSync(path, "");
}

const rows = [{ kind: "meta", node: process.version }, { kind: "tree", files: FILES }];
const mask = (text) => text.replaceAll(SCRATCH, "SCRATCH");
for (const pattern of [
  "*", "?", "??", "a*", "*b", "*.conf", ".*", ".h*", "*.*", "a?b", "a??b", "a b*", "[ab]", "[a-c]", "[!a]", "[^a]", "[a", "a]*", "[]a]*", "[[:digit:]]", "[[:alpha:]]", "[.]hidden", "[0-9]*", "[A-Z]", "[\u00e9]", "?idden", "?hidden",
  "{a,b}*", "{a,b}.conf*", "{one,t*}", "{a,{b,x}}*", "{1..2}*", "{x,y}[xy]", "\\{x,y}*", "{x*", "{a}*", "{,a}b*", "a\\*", "\\a*", "\\[a*", "#*", "!*", "!(a)*", "+(a|b)*", "@(one|two)*", "?(a)b", "*(a)",
  "config.d/*", "config.d/.*", "config.*/*", "*/*", "*/*/*", "config.d/*/*", "config.d/*/", "config.d/10*/", "*/", "config.d//1*", "./a*", "config.d/../a*", "*/../a*", "config.d/./1*", ".dots/*", ".dots/.*", ".d*/*", "[.]dots/*",
  "**", "**/*", "**/x", "config.d/**", "config.d/**/", "config.d/**/*", "**/30*", "config.d/**/er/*", "**/.*", ".dots/**", "a**", "**b", "missing/*", "a/*", "none*", "empty.d/*", "CONFIG.D/*", "*/keep/*", "***", "**/**/x",
]) {
  const matches = [];
  let failed = null;
  try {
    for await (const match of glob(`${SCRATCH}/${pattern}`)) matches.push(match);
  } catch (error) {
    failed = error.code ?? error.name;
  }
  const parents = new Set(matches.map((match) => dirname(match)));
  const [parent] = parents;
  const names = parents.size === 1 && matches.length > 1 ? readdirSync(parent).map((name) => `${parent}/${name}`).filter((path) => matches.includes(path)) : null;
  rows.push({ kind: "glob", pattern, matches: matches.map(mask).sort(), failed, listed: names && names.length === matches.length ? names.every((path, index) => path === matches[index]) : null });
}

const ascii = (value) => JSON.stringify(value).replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`);
const lines = rows.map(ascii);
const leaks = lines.filter((line) => /1TB|\/home\b|\/media\//.test(line)).length;
const outside = rows.filter(({ matches }) => matches?.some((match) => !match.startsWith("SCRATCH"))).length;
const count = (value) => rows.filter(({ listed }) => listed === value).length;
const summary = `rows ${rows.length}, leaks ${leaks}, outside ${outside}, failed ${rows.filter(({ failed }) => failed).length}, in listing order ${count(true)}, in another ${count(false)}`;
if (process.argv[2] === "small") {
  for (const pattern of ["a*", "config.d/*"]) console.log(ascii(rows.find((row) => row.pattern === pattern)));
  console.log(summary);
} else if (process.argv[2] === "record") {
  if (taken || leaks > 0 || outside > 0) {
    console.log(`not written: exists ${taken}, leaks ${leaks}, outside ${outside}`);
    process.exitCode = 1;
  } else {
    writeFileSync(out, `${lines.join("\n")}\n`);
    console.log(summary);
  }
}
