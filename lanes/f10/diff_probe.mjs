// Probe of the reference jsdiff 9.0.0: hunk headers, no-newline marker, word and char diffs.
import { structuredPatch, createTwoFilesPatch, diffLines, diffWords, diffChars, applyPatch, parsePatch } from "diff";

const show = (label, v) => console.log(label, JSON.stringify(v));

show("lines-basic", diffLines("a\nb\nc\n", "a\nx\nc\n"));
show("lines-noeol", diffLines("a\nb", "a\nb\n"));
show("sp-new", structuredPatch("f", "f", "", "x\ny\n", undefined, undefined, { context: 3 }));
show("sp-del", structuredPatch("f", "f", "x\ny\n", "", undefined, undefined, { context: 3 }));
show("sp-noeol-add", structuredPatch("f", "f", "a\nb", "a\nb\n", undefined, undefined, { context: 3 }));
show("sp-noeol-rm", structuredPatch("f", "f", "a\nb\n", "a\nb", undefined, undefined, { context: 3 }));
show("sp-noeol-both", structuredPatch("f", "f", "a\nb", "a\nc", undefined, undefined, { context: 3 }));
console.log(createTwoFilesPatch("a/f", "b/f", "1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n11\n12\n", "1\n2\n3\nX\n5\n6\n7\n8\n9\n10\n11\nY\n", "h1", "h2", { context: 2 }));
show("words", diffWords("The quick brown fox", "The slow brown  dog"));
show("chars", diffChars("abcde", "abXde"));
show("apply-ok", applyPatch("a\nb\nc\n", structuredPatch("f", "f", "a\nb\nc\n", "a\nx\nc\n", undefined, undefined, { context: 3 }), { autoConvertLineEndings: false, fuzzFactor: 0 }));
show("apply-bad", applyPatch("a\nZ\nc\n", structuredPatch("f", "f", "a\nb\nc\n", "a\nx\nc\n", undefined, undefined, { context: 3 }), { autoConvertLineEndings: false, fuzzFactor: 0 }));
show("parse", parsePatch("--- a\n+++ b\n@@ -1,2 +1,2 @@\n-x\n+y\n z\n"));
