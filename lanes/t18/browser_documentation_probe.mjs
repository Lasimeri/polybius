// Lane t18: rows of the original's core/src/browser-client/documentation.ts, from its compiled form
// (dist) under node, the original's runtime: two rows hold an error text of the engine, which bun
// words otherwise. No browser, no network. One JSON object per line, ASCII.
// Run: HOME=$PWD/lanes/t18/scratch/home /usr/bin/node lanes/t18/browser_documentation_probe.mjs
import { mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, resolve } from "node:path";

const here = import.meta.dirname;
if (!process.env.HOME || !`${resolve(process.env.HOME)}/`.startsWith(`${here}/scratch/`)) {
  console.error("browser_documentation_probe: HOME must lie under lanes/t18/scratch/");
  process.exit(78);
}
if (process.versions.bun) {
  console.error("browser_documentation_probe: this record is node's");
  process.exit(1);
}
const base = resolve(here, "../../..");
const packages = `${base}/ref/ZCodium-build/apps/zcode-cli/packages`;
const { loadBrowserDocumentation } = await import(`${packages}/core/dist/browser-client/documentation.js`);
const scratch = `${base}/target/t18/probe-scratch/browser_documentation`;

const lines = [];
const row = (kind, fields) =>
  lines.push(
    JSON.stringify({ kind, ...fields }).replace(
      /[\u007f-\uffff]/g,
      (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`,
    ),
  );
const ask = (root, name, descriptor) => {
  try {
    return { value: loadBrowserDocumentation(root, name, descriptor) };
  } catch (error) {
    return { error: { name: error.name, message: error.message } };
  }
};
const roots = {};
const site = (name, files) => {
  const root = `${scratch}/${name}`;
  mkdirSync(root, { recursive: true });
  for (const [path, text] of Object.entries(files)) {
    mkdirSync(dirname(`${root}/${path}`), { recursive: true });
    writeFileSync(`${root}/${path}`, text);
  }
  row("site", { site: name, files });
  roots[name] = root;
};
const both = (browser, tab) => ({
  ...(browser ? { browser: browser.map((id) => ({ id, description: "d" })) } : {}),
  ...(tab ? { tab: tab.map((id) => ({ id, description: "d" })) } : {}),
});
const descriptor = (type, capabilities = {}, more = {}) => ({ id: `${type}:1`, generation: 1, type, name: `The ${type}`, capabilities, ...more });
const descriptors = {
  none: undefined,
  iab: descriptor("iab"),
  iabFull: descriptor("iab", both(["visibility"], ["x"]), { apiSupportOverrides: { "BrowserUser.claimTab": true, "Tabs.finalize": true, "PlaywrightAPI.waitForTimeout": false } }),
  extension: descriptor("extension", both(["visibility"])),
  cdp: descriptor("cdp", both([], [])),
};
row("descriptors", { descriptors: { ...descriptors, none: null } });
const asked = (siteName, name, who) =>
  row("ask", { site: siteName, name: name ?? null, descriptor: who, ...ask(roots[siteName] ?? siteName, name, descriptors[who]) });

// No root at all, and a root that is not there.
for (const name of [undefined, "", "overview"]) row("noRoot", { name: name ?? null, ...ask(undefined, name, undefined) });
row("noRoot", { name: null, ...ask("", undefined, descriptors.iab) });
site("empty", {});
for (const name of [undefined, "", "overview"]) asked("empty", name, "none");
asked("empty", undefined, "iab");

// The plugin's own files.
const docs = `${packages}/browser-use-plugin/docs`;
site("shipped", Object.fromEntries(readdirSync(docs).sort().map((file) => [file, readFileSync(`${docs}/${file}`, "utf8")])));
for (const who of Object.keys(descriptors)) asked("shipped", undefined, who);
const shippedNames = JSON.parse(readFileSync(`${docs}/documents.json`, "utf8")).documents.flatMap(({ name, path }) => [name, path.replace(/\.md$/u, "")]);
for (const who of ["none", "iab", "iabFull", "cdp"])
  for (const name of [...new Set(shippedNames), "nothing", "overview.md"]) {
    const answer = ask(roots.shipped, name, descriptors[who]);
    row("shippedName", { name, descriptor: who, ...(answer.error ? answer : { length: answer.value.length, start: answer.value.slice(0, 60) }) });
  }

// One file alone, broken files, titles.
const api = (objects = {}, more = {}) => JSON.stringify({ version: 1, ...more, objects });
const one = { name: "m", kind: "method", signature: "m()" };
site("apiAlone", { "api.json": api({ A: { members: [one] } }) });
site("documentsAlone", { "documents.json": '{"title":"T","documents":[{"path":"a.md","name":"a"}]}', "a.md": "\n\ufeff A text \n\u00a0" });
site("brokenDocuments", { "documents.json": "{", "api.json": api() });
site("brokenApi", { "documents.json": "{}", "api.json": "{" });
site("brokenBoth", { "documents.json": "{" });
site("nullDocuments", { "documents.json": "null" });
site("nullList", { "documents.json": '{"documents":null,"title":null}', "api.json": api() });
site("emptyTitle", { "documents.json": '{"title":""}', "api.json": api() });
site("numberTitle", { "documents.json": '{"title":7}', "api.json": api() });
for (const name of ["apiAlone", "documentsAlone", "brokenDocuments", "brokenApi", "brokenBoth", "nullDocuments", "nullList", "emptyTitle", "numberTitle"]) {
  asked(name, undefined, "none");
  asked(name, undefined, "cdp");
  asked(name, "a", "none");
}

// The order of keys, hidden and declared members, empty parts.
site("api", {
  "api.json": `{"version":1,"entrypoints":["b","a"],"semantics":{"z":"last","10":"ten","9":"nine","a":"first"},"types":{"T":"{ a: 1 }","1":"one"},"objects":{"b":{"members":[]},"2":{"members":[${JSON.stringify(one)}]},"A":{"members":${JSON.stringify([
    { ...one, name: "hidden", documented: false },
    { ...one, name: "shown", documented: true, signature: "shown" },
    { name: "p", kind: "property", signature: "p: string" },
    { ...one, name: "notCdp", signature: "notCdp", unsupportedByDefaultIn: ["cdp"] },
    { ...one, name: "needs", signature: "needs", requiresCapabilities: ["browser:visibility"] },
    { ...one, name: "declared", declarations: [{ signature: "d1" }, { signature: "d2", documented: false }, { signature: "d3", unsupportedByDefaultIn: ["iab"] }, { signature: "d4", requiresCapabilities: ["tab:x"] }] },
    { ...one, name: "allHidden", signature: "allHidden", declarations: [{ signature: "d5", documented: false }] },
    { ...one, name: "allCut", signature: "allCut", declarations: [{ signature: "d6", unsupportedByDefaultIn: ["iab", "extension", "cdp"] }] },
    { ...one, name: "emptyList", signature: "emptyList", declarations: [], unsupportedByDefaultIn: [], requiresCapabilities: [] },
  ])}}}}`,
});
site("emptyParts", { "api.json": api({}, { entrypoints: [], semantics: {}, types: {} }) });
site("noMembers", { "api.json": api({ A: {}, B: { members: null } }) });
// Files with parts of other types than the interfaces say.
site("arrayObjects", { "api.json": '{"version":1,"objects":[{"members":[{"name":"m","kind":"method","signature":"m"}]}]}' });
site("unknownKind", { "api.json": api({ A: { members: [{ name: "m", kind: "event", signature: "m" }] } }) });
site("unknownBackend", { "api.json": api({ A: { members: [{ ...one, unsupportedByDefaultIn: ["webkit"] }, { ...one, signature: "n", unsupportedByDefaultIn: ["webkit", "cdp"] }] } }) });
site("noSignature", { "api.json": api({ A: { members: [{ name: "m", kind: "method" }, { name: "n" }] } }) });
site("numbers", { "api.json": '{"version":1,"entrypoints":[1],"semantics":{"a":2},"types":{"T":true},"objects":{"A":{"members":[{"name":3,"kind":4,"signature":5}]}}}' });
for (const name of ["api", "emptyParts", "noMembers", "arrayObjects", "unknownKind", "unknownBackend", "noSignature", "numbers"])
  for (const who of Object.keys(descriptors)) asked(name, undefined, who);

// Which document applies, and which is found by its name.
const when = (path, condition, more = {}) => ({ path: `${path}.md`, when: condition, ...more });
const documents = [
  { name: "noPath" },
  { path: "missing.md", name: "missing" },
  { path: "blank.md", name: "blank" },
  { path: "sub/deep.md" },
  { path: "x.md.md" },
  { path: "plain.txt", name: "text" },
  { path: "lookup.md", mode: "lookup" },
  when("types", { browserTypes: ["iab", "extension"] }),
  when("noTypes", { browserTypes: [] }),
  when("anyWhen", {}),
  when("browserCapability", { requiredBrowserCapabilities: ["visibility"] }),
  when("tabCapability", { requiredTabCapabilities: ["x"] }),
  when("emptyLists", { requiredBrowserCapabilities: [], requiredTabCapabilities: [], requiredApiMembers: [] }),
  when("member", { requiredApiMembers: ["A.claim"] }),
  when("unknownMember", { requiredApiMembers: ["A.nothing", "B.x.y"] }),
  when("badMember", { requiredApiMembers: ["claim"] }),
  when("dotMember", { requiredApiMembers: [".claim"] }),
  when("twiceA", { browserTypes: ["cdp"] }, { name: "twice" }),
  when("twiceB", { browserTypes: ["iab"] }, { name: "twice" }),
];
const texts = ["blank", "sub/deep", "x.md", "lookup", "types", "noTypes", "anyWhen", "browserCapability", "tabCapability", "emptyLists", "member", "unknownMember", "badMember", "dotMember", "twiceA", "twiceB"];
site("documents", {
  "api.json": api({ A: { members: [{ ...one, name: "claim", unsupportedByDefaultIn: ["iab", "cdp"] }] } }),
  "documents.json": JSON.stringify({ title: "Which", documents }),
  "plain.txt": "text of plain",
  ...Object.fromEntries(texts.map((name) => [`${name}.md`, name === "blank" ? " \n " : `  text of ${name}\n`])),
});
for (const who of Object.keys(descriptors)) {
  asked("documents", undefined, who);
  for (const name of [...texts, "noPath", "missing", "deep", "x", "text", "plain.txt", "plain", "twice"]) asked("documents", name, who);
}

writeFileSync(`${here}/browser_documentation_probe.out`, `${lines.join("\n")}\n`);
console.log(`browser_documentation_probe: ${lines.length} lines`);
