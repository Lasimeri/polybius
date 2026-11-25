// Observes the `ignore` npm package (5.3.2): the regular expression it builds for a pattern and
// what it ignores, so that zc-libs ignore.rs can pin the same results.
// Run: ./x js lanes/f11/probe-ignore.mjs [rust|multi|errors]
import { createRequire } from "node:module";
const require = createRequire("/media/1TB-NVMe/zcode-TUI_RustPort/ref/ZCodium-build/node_modules/");
const ignore = require("ignore");

const part = process.argv[2] ?? "rust";

const paths = [
  "a", "a/", "a/b", "a/b/", "a/b/c", "a/b/c.js", "b", "b/a", "foo", "foo/", "foo/bar", "x/foo",
  "x/foo/", "x/foo/bar", "node_modules/", "node_modules/pkg/index.js", "src/node_modules/",
  ".git/", ".git/config", "a.js", "dir/a.js", "abc.d/", "abc.d/x", "A", "FOO/", "*", "a*", "#x",
  "!x", "a b", "a ", "[a]", "a]", "ab", "abc", "a\\b", "\u00e9", "z/y/x/w/v", "cmake-build-debug/",
  "x.egg-info/", "a/b/c/d", "a/c", "ab/c", "a/ab",
];

const patterns = [
  "a", "a/", "/a", "/a/", "a/b", "a/b/", "/a/b", "a/*", "a/*/", "a/**", "**/a", "**/a/b", "a/**/b",
  "a/**/**/b", "**", "/**", "**/", "*", "/*", "*/", "*.js", "*.js/", "a*", "*a", "a*b", "a?", "?",
  "??", "a/?", "abc.*/", "abc.*", "foo/**", "foo/**/", "**/foo/bar", "**/foo/**", "!a", "\\!a", "#a",
  "\\#a", "a\\ ", "a  ", "a \\ ", "a\\\\ ", "\\", "a\\", "a\\\\", "\\*", "a\\*", "\\\\*", "\\?", "a\\?",
  "[a]", "[a-c]", "[c-a]", "[!a]", "[^a]", "[]", "[", "\\[a]", "\\\\[a]", "a[", "[a", "[a-]", "[-a]",
  "a[b", "a]", "[a/b]", "[\\]", "[a\\]", "[a\\\\]", ".git/", "node_modules/", "cmake-build-*/",
  "bazel-*/", "*.egg-info/", "cmakefiles/", "A", "FOO/", "foo", "FOO", "\u00e9", "*\u00e9", "a b", "a\\ b",
  "a/b/c", "a/b/**", "a/**/c", "/a/**/d", "!", "! ", "  ", "", "\ufeffa", "a.js", "*.JS", "a\\b",
  "\\a", "\\d", "\\x41", "\\n", "(a)", "a|b", "a+b", "a{b}", "a$", "^a", "a.b", "a..", "*/*", "*/**",
  "**/**", "a/./b", "a//b", "/", "//", "a/", "\\/a", "a\\/", "*\\*", "\\**", "***", "a***b", "a*/b",
  "a**b", "a/**b", "**a/b", "**/*.js", "**/a/**/b/**", "*.[ch]", "[a-z]*", "*[0-9]", "\\[", "\\]",
];

const bits = (ig) => paths.map((p) => (ig.ignores(p) ? "1" : "0")).join("");
const rustStr = (s) =>
  '"' +
  Array.from(s)
    .map((ch) => {
      const cp = ch.codePointAt(0);
      if (ch === "\\") return "\\\\";
      if (ch === '"') return '\\"';
      if (cp < 0x20 || cp === 0x7f || cp === 0xfeff || cp > 0x7e) return `\\u{${cp.toString(16)}}`;
      return ch;
    })
    .join("") +
  '"';

if (part === "rust") {
  console.log("// paths:", JSON.stringify(paths));
  for (const pattern of patterns) {
    let source = "";
    let bitString;
    let thrown = "";
    try {
      const ig = ignore().add(pattern);
      source = ig._rules.length ? ig._rules[0].regex.source : "-";
      const neg = ig._rules.length ? ig._rules[0].negative : false;
      bitString = bits(ig);
      console.log(`        (${rustStr(pattern)}, ${rustStr(source)}, ${neg}, "${bitString}"),`);
    } catch (e) {
      thrown = e.message;
      console.log(`        // ${JSON.stringify(pattern)} threw ${thrown}`);
    }
  }
}

if (part === "multi") {
  const scenarios = [
    ["node_modules/\n!node_modules/keep.js", ["node_modules/", "node_modules/keep.js", "node_modules/x/y"]],
    ["*.log\n!important.log\nbuild/", ["a.log", "important.log", "dir/important.log", "build/", "build/x.log", "src/build/"]],
    ["/build\n!/build/keep\nbuild/keep/x", ["build", "build/", "build/keep", "build/keep/x", "src/build"]],
    ["a/**\n!a/b", ["a", "a/", "a/b", "a/c", "a/b/c"]],
    ["*\n!*/\n!*.rs", ["a.txt", "a.rs", "src/", "src/a.rs", "src/a.txt", "src/deep/x.rs"]],
    ["*\n!/src\n!/src/**", ["src", "src/", "src/a.rs", "other", "other/x"]],
    ["# comment\n\n  \n\\#hash\n\\!bang\n!neg\ntrail   \nesc\\ ", ["#hash", "!bang", "neg", "trail", "trail ", "esc ", "esc"]],
    ["dir/\r\nfile.txt\r\n", ["dir/", "dir/x", "file.txt", "d/file.txt", "dir"]],
    ["Foo\nBAR/", ["foo", "FOO", "foo/", "bar/", "Bar/x"]],
    ["/*\n!/foo\n/foo/*\n!/foo/bar", ["a", "foo", "foo/", "foo/x", "foo/bar", "foo/bar/baz"]],
  ];
  for (const [text, list] of scenarios) {
    const ig = ignore().add(text);
    const row = list
      .map((p) => {
        const t = ig.test(p);
        return `${ig.ignores(p) ? 1 : 0}${t.ignored ? 1 : 0}${t.unignored ? 1 : 0}`;
      })
      .join(" ");
    console.log(`        (${rustStr(text)}, &[${list.map(rustStr).join(", ")}], "${row}"),`);
  }
  const ig = ignore({ ignorecase: false }).add("Foo\nbar/");
  console.log("case sensitive:", ["Foo", "foo", "bar/", "BAR/"].map((p) => ig.ignores(p)).join(" "));
  console.log("filter:", JSON.stringify(ignore().add("*.js\n!keep.js").filter(["a.js", "keep.js", "b.txt", "d/c.js"])));
}

if (part === "errors") {
  for (const p of ["", "/a", "./a", "../a", ".", "..", "...", ".../a", "a/../b", "a/./b", "\\a", "a\\b", "C:/x", " "]) {
    try {
      console.log(JSON.stringify(p).padEnd(10), ignore().add("x").ignores(p));
    } catch (e) {
      console.log(JSON.stringify(p).padEnd(10), e.constructor.name, e.message);
    }
  }
  console.log("isPathValid:", ["", "a", "/a", "./a", "..", "a/b"].map((p) => ignore.isPathValid(p)).join(" "));
  const relaxed = ignore({ allowRelativePaths: true }).add("a");
  console.log("allowRelativePaths:", ["../a", "/a", "./a", "a"].map((p) => relaxed.ignores(p)).join(" "));
  for (const bad of ["[", "\\x", "a\\"]) {
    try {
      console.log("bad", JSON.stringify(bad), ignore().add(bad)._rules.length);
    } catch (e) {
      console.log("bad", JSON.stringify(bad), e.constructor.name, e.message);
    }
  }
}
