// Lane t18 run 39, step c0: which short Markdown texts the terminal library's highlighter answers
// without the highlights of their mark. Every heading mark with words of several lengths and kinds and
// three ends, and the other single marks with one, two and three letters.
//   text   {text, highlights: [start, end, group, meta], tree: the syntax tree of the block grammar}
// Writes lanes/t18/markdown_short_probe.out, read by the tests of crates/zc-term/src/markdown_spans.rs.
// Run (repository root): HOME=$PWD/lanes/t18/scratch/home ./x js lanes/t18/markdown_short_probe.ts [OUT]
import "./home_guard.ts";
import { ask, treeOf } from "./syntax.ts";
import { record } from "./transcript_frames.ts";
const { out, write } = record("markdown_short_probe");

const texts = new Set<string>();
const words = ["", " ", "a", "ab", "abc", "abcd", "abcdefgh", "a b", "a b c", "1", "\u00e9", "*a*", "`a`", "a.", ".", "[a]", "a #"];
for (const mark of ["#", "##", "###", "####", "#####", "######"]) {
  for (const word of words) {
    for (const end of ["", " ", "\n"]) texts.add(`${mark} ${word}${end}`);
  }
}
const starts = ["", "- ", "* ", "+ ", "1. ", "1) ", "> ", "- [ ] ", "- [x] ", "    ", "\t", "#", " # ", "#\t", "#  ", "```\n", "> # ", "- # ", "a\n# ", "\n# ", "# a\n# ", "a\n\n## "];
for (const start of starts) {
  for (const word of ["", "a", "ab", "abc"]) {
    for (const end of ["", "\n"]) texts.add(`${start}${word}${end}`);
  }
}
for (const text of ["---", "***", "___", "```", "~~~", "`a`", "*a*", "**a**", "~~a~~", "[a]", "<b>", "|a|", "a\n=", "a\n-", "a\n==", "ab\n--", "\\#"]) {
  for (const end of ["", "\n"]) texts.add(`${text}${end}`);
}
texts.delete("");
for (const text of texts) out("text", { text, highlights: await ask(text, "markdown"), tree: await treeOf(text, "markdown") });
write();
process.exit(0);
