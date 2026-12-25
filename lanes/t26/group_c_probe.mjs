// Rows of the original for three files of group C: bots/commandOrder.ts, bots/workspaceHelpers.ts
// and commands/commandFileParser.ts.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/group_c_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/group_c_probe.mjs record
//
// Every name and path is invented; no row holds a path or a time of the machine.
import { existsSync, writeFileSync } from "node:fs";

await import("../t23/node_ts_hooks.mjs");
const SERVICES = "/path/to/polybius-dev/ref/ZCodium-build/packages/services/src";
const rows = [{ kind: "meta", node: process.version }];

// bots/commandOrder.ts
const { BOT_MENU_COMMAND_ORDER } = await import(`${SERVICES}/bots/commandOrder.ts`);
rows.push({ kind: "command-order", answer: [...BOT_MENU_COMMAND_ORDER] });

// bots/workspaceHelpers.ts: a call that answers undefined is a row with null.
const help = await import(`${SERVICES}/bots/workspaceHelpers.ts`);
const PATHS = ["/w/one", "/w/one/", "C:\\w\\two", "C:\\w\\two\\", "a", "", "/", "\\", "/w/ b ", "/w//c"];
for (const path of PATHS) {
  for (const identity of [undefined, "", "  ", "id-1", " id-1 ", "\ufeffid\u00a0"]) {
    rows.push({
      kind: "workspace-ref", path, ...(identity === undefined ? {} : { identity }),
      key: help.getWorkspaceKey(path, identity), label: help.getWorkspaceLabel(path),
      answer: help.createWorkspaceRef(path, identity),
    });
  }
}
const REFS = [
  { id: "p1", label: "One", workspacePath: "/w/one" },
  { id: "id-2", label: "Two", workspacePath: "/w/two", workspaceIdentity: "id-2" },
  { id: "p3", label: "Same", workspacePath: "/w/three", rootPaths: ["/r/a", "/r/b"] },
  { id: "p4", label: "same", workspacePath: "/w/four", workspaceIdentity: "id-4", rootPaths: ["/r/c"] },
  { id: "p5", label: "\u00c4RGER", workspacePath: "/w/five", workspaceIdentity: "", rootPaths: ["/r/b", "/r/d"] },
  { id: "7up", label: " Seven ", workspacePath: "/w/one", workspaceIdentity: " id-7 " },
];
rows.push({ kind: "refs", refs: REFS });
const ALLOWED = [
  [], ["*"], ["p1"], ["p1", "p1"], [" p1 ", "id-2", ""], ["", " "], ["p1", "*"], [" * "], ["p3", "p5", "p4"], ["none"],
  ["/r/a", "/r/b", "/r/c", "/r/d"], ["/w/one", "/w/two"], ["id-4", "p4", "id-7", " id-7 "], ["P1"], ["id-2", "/w/two"],
];
for (const allowed of ALLOWED) {
  rows.push({
    kind: "allowed", allowed,
    normalized: help.normalizeAllowedWorkspaces(allowed),
    configured: help.normalizeConfiguredAllowedWorkspaces(allowed, REFS),
    configuredWithout: help.normalizeConfiguredAllowedWorkspaces(allowed, []),
    is: ["p1", "*", "", "id-2", "none"].map((id) => [id, help.isWorkspaceAllowed(id, allowed)]),
    filtered: help.filterAllowedWorkspaces(REFS, allowed).map((it) => it.id),
    first: help.firstAllowedWorkspace(REFS, { allowedWorkspaces: allowed })?.id ?? null,
  });
}
const VALUES = [
  "1", " 2 ", "6", "7", "0", "-1", "+3", "2abc", "7up", "1.9", "0x2", "1e1", "99999999999999999999", "", " ", "p1", "P1", "id-2",
  "one", "ONE", " two ", "same", "SAME", "\u00e4rger", "\u00c4rger", "seven", " Seven ", "/w/one", "/w/two", "/W/two", "id-4",
  "id-7", " id-7 ", "/r/a", "none", "\u0661",
];
for (const value of VALUES) {
  for (const allowed of [[], ["p1", "id-2", "p4"]]) {
    rows.push({ kind: "resolve", value, allowed, answer: help.resolveWorkspaceByValue(REFS, value, allowed)?.id ?? null });
  }
}

// commands/commandFileParser.ts
const { CommandFileParser } = await import(`${SERVICES}/commands/commandFileParser.ts`);
const HEAD = "---\ndescription: Says it\nargument-hint: [name]\nmodel: m1\n---\n\nDo it.\n";
const CONTENTS = [
  "", "Do it.", "  Do it.\n\n", HEAD, HEAD.replaceAll("\n", "\r\n"), "text first\n---\ndescription: a\n---\nrest",
  "---\ndescription: a\nno end", "---\n---\nrest", "---\n---\n---\nrest", " --- \ndescription: a\n\t---\t\nrest",
  "---\ndescription:\n  one\n\ttwo  \n\nthree\n  four\n---\nx", "---\ndescription: a: b:c\n---\nx",
  "---\nDescription: A\nARGUMENT-HINT: B\n---\nx", "---\ndescription : a\nargument-hint\t: b\n---\nx",
  "---\ndescription: a\ndescription: b\n---\nx", "---\nother:\n  description: a\n---\nx", "---\n description: a\n---\nx",
  "---\ndescription:\nargument-hint: b\n---\nx", "---\ndescription: a\n# note\n  b\nother: c\n  d\n---\nx",
  "---\ndescription: \"quoted\"\n---\nx", "---\nd\u00e9: a\ndescription: \u00a0b\ufeff\n---\nx", "\ufeff---\ndescription: a\n---\nx",
  "---\n\u00a0description: a\n---\nx", "---\r\ndescription: a\r\n  b\r\n---\r\nx\r\n", "---\n: a\ndescription: b\n---\nx",
];
for (const content of CONTENTS) {
  rows.push({ kind: "parse", content, path: "/c/do.md", answer: CommandFileParser.parseCommandFile(content, "/c/do.md") });
}
for (const path of ["", "do", "do.MD", "do.md.md", "/c/", "C:\\c\\do.md", "/c\\/do.txt", ".md", "/c/a b.md", "/c/do.md\n"]) {
  rows.push({ kind: "parse", content: "x", path, answer: CommandFileParser.parseCommandFile("x", path) });
}
const CONFIGS = [
  { name: "/do", prompt: "Do it." }, { name: "/do", prompt: "" }, { name: "/do", prompt: "Do it.\n", description: " Says it " },
  { name: "/do", prompt: "x", argumentHint: "[name]\n" }, { name: "/do", prompt: "x", description: "a\nb", argumentHint: "h" },
  { name: "/do", prompt: "x", description: " ", argumentHint: "" },
];
for (const config of CONFIGS) {
  for (const existing of [undefined, "", HEAD, CONTENTS[10], CONTENTS[15], CONTENTS[18], CONTENTS[4]]) {
    rows.push({
      kind: "generate", config, ...(existing === undefined ? {} : { existing }),
      answer: CommandFileParser.generateCommandFileContent(config, "markdown", existing),
    });
  }
}

const ascii = (row) => JSON.stringify(row).replace(/[^\x20-\x7e]/g, (it) => `\\u${it.charCodeAt(0).toString(16).padStart(4, "0")}`);
const out = new URL("./group_c_probe.out", import.meta.url);
if (process.argv[2] === "small") {
  for (const kind of ["command-order", "workspace-ref", "allowed", "resolve", "parse", "generate"]) {
    console.log(kind, ascii(rows.filter((it) => it.kind === kind).at(3) ?? rows.find((it) => it.kind === kind)));
  }
} else if (process.argv[2] === "record" && !existsSync(out)) {
  writeFileSync(out, `${rows.map(ascii).join("\n")}\n`);
  console.log(`${rows.length} rows`);
} else {
  console.log("nothing written: say small or record, and a record is written once");
}
