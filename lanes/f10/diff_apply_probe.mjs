// Observes jsdiff 9.0.0 applyPatch with a fuzz factor (pinned in the diff.rs tests).
import { structuredPatch, applyPatch } from "diff";

const show = (label, v) => console.log(label + " " + JSON.stringify(v));
const patch = structuredPatch("f", "f", "1\n2\n3\n4\n5\n6\n7\n", "1\n2\n3\nX\n5\n6\n7\n", undefined, undefined, { context: 3 });
show("hunks", patch.hunks);
for (const [label, source] of [
  ["first-context-changed", "Q\n2\n3\n4\n5\n6\n7\n"],
  ["context-before-insert-changed", "1\n2\nQ\n4\n5\n6\n7\n"],
  ["trailing-context-changed", "1\n2\n3\n4\nQ\n6\n7\n"],
  ["deleted-line-changed", "1\n2\n3\nQ\n5\n6\n7\n"],
  ["extra-line-inside-context", "1\n2\nextra\n3\n4\n5\n6\n7\n"],
]) {
  for (const fuzz of [0, 1, 2]) {
    show(label + " fuzz=" + fuzz, applyPatch(source, patch, { autoConvertLineEndings: false, fuzzFactor: fuzz }));
  }
}
const big = structuredPatch("f", "f", Array.from({ length: 20000 }, (_, i) => "line " + i + "\n").join(""),
  Array.from({ length: 20000 }, (_, i) => (i % 997 === 0 ? "edit " : "line ") + i + "\n").join(""),
  undefined, undefined, { context: 3 });
show("big-hunks", big.hunks.length);
