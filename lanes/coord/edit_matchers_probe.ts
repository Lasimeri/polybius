// Prints what the original edit matchers answer for the cases pinned in
// crates/zc-core/src/tool/edit_matchers.rs. Run: ./x js lanes/coord/edit_matchers_probe.ts
import {
  findEditMatch,
  normalizeReplacementForMatch,
  preserveQuoteStyle,
  stripReadLineNumberPrefixes,
} from "/path/to/polybius-dev/Source_Examples/ZCodium/apps/zcode-cli/packages/core/src/tool/edit-matchers.ts";

const find = (content: string, search: string, replaceAll: boolean) =>
  JSON.stringify(findEditMatch({ content, search, replaceAll }));
const curly = "say " + String.fromCodePoint(0x201c) + "hi" + String.fromCodePoint(0x201d) + " and it" + String.fromCodePoint(0x2019) + "s done";
const code = "fn main() {\n\tlet a = 1;\n\tlet b = 2;\n}\n";
const anchor = "start\n  the quick brown fox jumps\nend\n";
const rows: [string, unknown][] = [
  ["exact twice", find("a b a b a", "a b", false)],
  ["exact replace all", find("aaaa", "aa", true)],
  ["none", find("abc", "x", false)],
  ["double quotes", find(curly, '"hi"', false)],
  ["apostrophe", find(curly, "it's", false)],
  ["ambiguous quotes", find("" + String.fromCodePoint(0x2018) + "a" + String.fromCodePoint(0x2019) + " 'a" + String.fromCodePoint(0x2019) + "", "'a'", false)],
  ["strip ok", stripReadLineNumberPrefixes("1: a\n22\tb")],
  ["strip partial", stripReadLineNumberPrefixes("1: a\nb")],
  ["strip no space", stripReadLineNumberPrefixes("1:a")],
  ["strip cr", stripReadLineNumberPrefixes("1: a\r\n2: b")],
  ["line numbers", find("fn a() {\n    b\n}", "1: fn a() {\n2:     b", false)],
  ["unescape", normalizeReplacementForMatch("escape_normalized" as never, 'a\\nb\\t\\"c\\"\\$')],
  ["unescape doubled", normalizeReplacementForMatch("escape_normalized" as never, "\\\\n")],
  ["unescape other", normalizeReplacementForMatch("escape_normalized" as never, "\\x\\")],
  ["escape find", find("line one\nline two", "one\\nline", false)],
  ["unicode find", find("un caf" + String.fromCodePoint(0xe9) + " noir", "caf\\u00e9", false)],
  ["unicode shielded", find("x \\\\u00e9 y", "\\\\u00e9", false)],
  ["trimmed", find(code, "let a = 1;  \n   let b = 2;", false)],
  ["trimmed replace all", find(code, "let a = 1;  \n   let b = 2;", true)],
  ["trailing empty", find(code, "  let a = 1;\n", false)],
  ["anchor close", find(anchor, "start\nthe quick brown fox jumped\nend", false)],
  ["anchor far", find(anchor, "start\nsomething else entirely\nend", false)],
  ["empty search", find("ab", "", false)],
  ["quotes same", preserveQuoteStyle('"a"', '"a"', '"b"')],
  ["quotes double", preserveQuoteStyle('"a"', "" + String.fromCodePoint(0x201c) + "a" + String.fromCodePoint(0x201d) + "", 'say "b" ("c")')],
  ["quotes single", preserveQuoteStyle("it's", "it" + String.fromCodePoint(0x2019) + "s", "don't say 'no'")],
  ["quotes dash", preserveQuoteStyle("'a'", "" + String.fromCodePoint(0x2018) + "a" + String.fromCodePoint(0x2019) + "", "" + String.fromCodePoint(0x2014) + "'x'")],
];
for (const [name, value] of rows) console.log(`${name}\t${typeof value === "string" ? value : JSON.stringify(value)}`);
