// Observes jsdiff 9.0.0 parsePatch/formatPatch on hand-written patches (Git dialect, quoting,
// several files, errors). The outputs are pinned in the tests of crates/zc-libs/src/diff.rs.
import { parsePatch, formatPatch, applyPatch } from "diff";

const cases = {
  gitRename: "diff --git a/old name.txt b/new name.txt\nsimilarity index 90%\nrename from old name.txt\nrename to new name.txt\nindex 123..456 100644\n--- a/old name.txt\n+++ b/new name.txt\n@@ -1,2 +1,2 @@\n keep\n-old\n+new\n",
  gitCreate: "diff --git a/n.txt b/n.txt\nnew file mode 100644\nindex 0000000..e69de29\n--- /dev/null\n+++ b/n.txt\n@@ -0,0 +1,2 @@\n+x\n+y\n",
  gitQuoted: "diff --git \"a/caf\\303\\251.txt\" \"b/caf\\303\\251.txt\"\nindex 1..2 100644\nBinary files \"a/caf\\303\\251.txt\" and \"b/caf\\303\\251.txt\" differ\n",
  gitModeOnly: "diff --git a/run.sh b/run.sh\nold mode 100644\nnew mode 100755\n",
  gitDelete: "diff --git a/gone.txt b/gone.txt\ndeleted file mode 100644\nindex e69de29..0000000\n--- a/gone.txt\n+++ /dev/null\n@@ -1 +0,0 @@\n-bye\n",
  twoFiles: "Index: one.txt\n===================================================================\n--- one.txt\t2020-01-01\n+++ one.txt\t2020-01-02\n@@ -1,3 +1,3 @@\n a\n-b\n+B\n c\nIndex: two.txt\n===================================================================\n--- two.txt\n+++ two.txt\n@@ -1 +1,2 @@\n-x\n+x\n+y\n\\ No newline at end of file\n",
  hunkOnly: "@@ -1,2 +1,2 @@\n a\n-b\n+c\n",
  hgHeader: "diff -r 9117c6561b0b -r 273ce12ad8f1 .hgignore\n--- a/.hgignore\n+++ b/.hgignore\n@@ -1 +1 @@\n-x\n+y\n",
  junkBetween: "Only in dir: file\n--- a\n+++ b\n@@ -1 +1 @@\n-x\n+y\nsome prose after the hunk\n",
  emptyContextLine: "--- a\n+++ b\n@@ -1,3 +1,3 @@\n a\n\n-c\n+d\n",
  backslashNames: "--- a\\\\b\t(old)\n+++ \"c\\td\"\t(new)\n@@ -1 +1 @@\n-x\n+y\n",
  missingPlus: "--- a\n@@ -1 +1 @@\n-x\n+y\n",
  badCount: "--- a\n+++ b\n@@ -1,3 +1,3 @@\n a\n-b\n+c\n",
  tooMany: "--- a\n+++ b\n@@ -1 +1 @@\n-x\n+y\n+z\n",
  invalidLine: "--- a\n+++ b\n@@ -1,2 +1,2 @@\n a\n?b\n",
  empty: "",
};

for (const [name, text] of Object.entries(cases)) {
  let out;
  try {
    const parsed = parsePatch(text);
    let formatted;
    try { formatted = formatPatch(parsed); } catch (e) { formatted = "FORMAT-THROW: " + e.message; }
    out = JSON.stringify(parsed) + "\n   format=" + JSON.stringify(formatted);
  } catch (e) {
    out = "THROW: " + e.message;
  }
  console.log(name + ": " + out);
}

const src = "a\nb\nc\nd\ne\n";
const patch = parsePatch("--- a\n+++ b\n@@ -2,2 +2,2 @@\n b\n-c\n+C\n")[0];
console.log("apply-shifted " + JSON.stringify(applyPatch("x\ny\n" + src, patch, { autoConvertLineEndings: false })));
console.log("apply-crlf-default " + JSON.stringify(applyPatch("a\r\nb\r\nc\r\n", parsePatch("--- a\n+++ b\n@@ -1,3 +1,3 @@\n a\n-b\n+B\n c\n")[0])));
console.log("apply-crlf-off " + JSON.stringify(applyPatch("a\r\nb\r\nc\r\n", parsePatch("--- a\n+++ b\n@@ -1,3 +1,3 @@\n a\n-b\n+B\n c\n")[0], { autoConvertLineEndings: false })));
console.log("apply-empty-hunks " + JSON.stringify(applyPatch("keep\n", { oldFileName: "a", newFileName: "b", hunks: [] })));
console.log("apply-beyond-eof-insert " + JSON.stringify(applyPatch("a\nb\n", { hunks: [{ oldStart: 6, oldLines: 0, newStart: 6, newLines: 1, lines: ["+z"] }] })));
