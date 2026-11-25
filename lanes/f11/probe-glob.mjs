// Runs a verbatim copy of the glob matcher of apps/zcode-cli/packages/adapters/src/fs/index.ts
// (createGlobMatcher and its helpers) over a corpus, to pin the compat mode of zc-libs glob.rs.
// Run: ./x js lanes/f11/probe-glob.mjs
import { basename } from "node:path";

function createGlobMatcher(pattern) {
  const normalized = normalizeGlobPattern(pattern);
  const regex = globPatternToRegExp(normalized);
  const basenameRegex = normalized.includes("/") ? undefined : globPatternToRegExp(normalized);
  return (relativePath, fileName) => regex.test(relativePath) || (basenameRegex ? basenameRegex.test(fileName) : false);
}
function normalizeGlobPattern(pattern) {
  return pattern.replaceAll("\\", "/").replace(/^\.\//, "");
}
function globPatternToRegExp(pattern) {
  let regex = "^";
  for (let index = 0; index < pattern.length; index += 1) {
    const char = pattern[index];
    const next = pattern[index + 1];
    if (char === "*") {
      if (next === "*") {
        const afterNext = pattern[index + 2];
        if (afterNext === "/") {
          regex += "(?:.*/)?";
          index += 2;
        } else {
          regex += ".*";
          index += 1;
        }
      } else {
        regex += "[^/]*";
      }
      continue;
    }
    if (char === "?") {
      regex += "[^/]";
      continue;
    }
    if (char === "{") {
      const end = pattern.indexOf("}", index + 1);
      if (end > index) {
        const alternatives = pattern.slice(index + 1, end).split(",").map(escapeRegExp).join("|");
        regex += `(?:${alternatives})`;
        index = end;
        continue;
      }
    }
    regex += escapeRegExp(char ?? "");
  }
  regex += "$";
  return new RegExp(regex);
}
function escapeRegExp(value) {
  return value.replace(/[\\^$.*+?()[\]{}|]/g, "\\$&");
}

const paths = [
  "a.ts", "src/a.ts", "src/b/c.ts", "src/b/c.tsx", "a.tsx", ".hidden", ".github/w.yml", "src/.x.ts",
  "README.md", "a", "abc", "a/b", "a/b/c", "a/x/b", "a/x/y/b", "ab", "a.b", "a+b", "(x)", "^a$", "x/q/y",
  "x/y", "dir/a/js/f.js", "dir/b/f.js", "a{b}c", "a{b", "{}", "foo/bar/baz.ts", "bar/baz.ts", "bar",
  "src\\a.ts", "a.TS", "a/", "src/", "[ab]", "a?c", "axc",
];
const patterns = [
  "*.ts", "**/*.ts", "src/**/*.ts", "src/*", "*.{ts,tsx}", "**/{a,b}/*.js", "a?c", "[ab]", "a.b",
  "**", "*", "a/**", "a/**/b", "./src/*.ts", "src\\*.ts", "{a,b", "{}", "{,a}", "a{b}c", "**/", "**.ts",
  "a**b", "(x)", "a+b", "^a$", "*/x", "x/*/y", "**/bar", "bar", "a/b", "src/**", "**/c.ts", "{a,ab}",
  "a/**/**/b", "*.*", "?", "??", "x/**/y", "**/*", ".*", "*.t?", "{*.ts,README.md}", "a/*/b",
];
const rustStr = (s) => '"' + s.replaceAll("\\", "\\\\").replaceAll('"', '\\"') + '"';
console.log("// paths:", JSON.stringify(paths));
for (const pattern of patterns) {
  const matcher = createGlobMatcher(pattern);
  const bits = paths.map((p) => (matcher(p, basename(p)) ? "1" : "0")).join("");
  console.log(`        (${rustStr(pattern)}, "${bits}"),`);
}
