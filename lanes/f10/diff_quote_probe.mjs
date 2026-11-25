// Observes how jsdiff 9.0.0 formatPatch quotes file names and handles Git patches that were built by hand.
import { formatPatch, parsePatch, structuredPatch, createPatch, diffLines, diffWords, diffChars } from "diff";

const show = (label, v) => console.log(label + " " + JSON.stringify(v));
show("quote", formatPatch({ oldFileName: 'a b\t"é"\\', newFileName: "plain", oldHeader: "H", hunks: [] }));
show("git-create-fmt", formatPatch({ isGit: true, isCreate: true, oldFileName: "/dev/null", newFileName: "b/new.txt", hunks: [{ oldStart: 1, oldLines: 0, newStart: 1, newLines: 1, lines: ["+z"] }] }));
show("git-delete-fmt", formatPatch({ isGit: true, isDelete: true, oldFileName: "a/old.txt", newFileName: "/dev/null", oldMode: "100755", hunks: [] }));
show("git-copy-fmt", formatPatch({ isGit: true, isCopy: true, oldFileName: "a/s.txt", newFileName: "b/t.txt", hunks: [] }));
show("git-nofile", (() => { try { return formatPatch({ isGit: true, hunks: [] }); } catch (e) { return "THROW " + e.message; } })());
show("multi-omit", (() => { try { return formatPatch([{ oldFileName: "a", newFileName: "a", hunks: [] }, { oldFileName: "b", newFileName: "b", hunks: [] }], { includeIndex: false, includeUnderline: false, includeFileHeaders: false }); } catch (e) { return "THROW " + e.message; } })());
show("createPatch", createPatch("f.txt", "one\ntwo\n", "one\n2\n", undefined, undefined, { context: 1 }));
show("createPatch-same", createPatch("f.txt", "same\n", "same\n"));
show("words-ws", diffWords("a  b\tc", "a b c"));
show("words-nl", diffWords("foo\nbar baz", "foo baz"));
show("chars-emoji", diffChars("a\u{1F600}b", "a\u{1F601}b"));
show("lines-crlf", diffLines("a\r\nb\r\n", "a\nb\n"));
show("lines-cr-only", diffLines("a\rb", "a\rc"));
