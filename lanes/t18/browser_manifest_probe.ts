// Lane t18: rows of the original's core/src/browser-client/manifest.ts: the fallback manifest, the
// loading of api.json, the policy, and the names that the proxy leaves visible. No browser, no
// network. One JSON object per line, ASCII.
// Run: HOME=$PWD/lanes/t18/scratch/home ./x js lanes/t18/browser_manifest_probe.ts
import "./home_guard.ts";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";

const base = `${import.meta.dir}/../../..`;
const packages = `${base}/ref/ZCodium-build/apps/zcode-cli/packages`;
const { BrowserApiPolicy, createBrowserApiProxy, loadBrowserApiManifest } = await import(
  `${packages}/core/src/browser-client/manifest.ts`
);
const scratch = `${base}/target/t18/probe-scratch/browser_manifest`;

const lines: string[] = [];
const row = (kind: string, fields: Record<string, unknown>) =>
  lines.push(
    JSON.stringify({ kind, ...fields }).replace(
      /[\u007f-\uffff]/g,
      (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`,
    ),
  );

const fallback = loadBrowserApiManifest();
row("fallback", { value: fallback });
const loaded = (value: any) =>
  value === fallback ? { fallback: true } : { fallback: false, value, order: Object.keys(value.objects) };

const member = { name: "m", kind: "method", signature: "m()" };
const texts: Record<string, string> = {
  valid: JSON.stringify({ version: 1, objects: { A: { members: [member] } } }),
  full: JSON.stringify({
    version: 3, entrypoints: ["agent.browsers"], semantics: { z: "last", 1: "one", a: "first" }, types: { T: "{ a: 1 }" },
    objects: {
      B: { members: [{ ...member, command: "c", documented: false, unsupportedByDefaultIn: ["cdp"], requiresCapabilities: ["tab:x"],
        declarations: [{ signature: "m(a)" }, { signature: "m(b)", documented: true, unsupportedByDefaultIn: [], requiresCapabilities: ["x"] }] }] },
      A: { members: [{ name: "p", kind: "property", signature: "p: string" }] },
    },
  }),
  numericOrder: '{"version":1,"objects":{"b":{"members":[]},"2":{"members":[]},"a":{"members":[]},"1":{"members":[]}}}',
  fractionVersion: '{"version":1.5,"objects":{}}',
  textVersion: '{"version":"1","objects":{}}',
  noVersion: '{"objects":{}}',
  noObjects: '{"version":1}',
  nullObjects: '{"version":1,"objects":null}',
  textObjects: '{"version":1,"objects":"A"}',
  noMembers: '{"version":1,"objects":{"A":{},"B":{"members":null}}}',
  nullFields: '{"version":1,"entrypoints":null,"semantics":null,"types":null,"objects":{}}',
  duplicate: '{"version":1,"objects":{"A":{"members":[]},"B":{"members":[]},"A":{}}}',
  nullRoot: "null",
  arrayRoot: "[]",
  textRoot: '"x"',
  empty: "",
  broken: '{"version":1,"objects":{}',
  byteOrderMark: '\ufeff{"version":1,"objects":{}}',
  spaces: ' \n{"version":1,"objects":{}}\n ',
  // The port reads these as no manifest; the original takes them as they are.
  arrayObjects: '{"version":1,"objects":[{"members":[]}]}',
  unknownKind: '{"version":1,"objects":{"A":{"members":[{"name":"m","kind":"event","signature":"m"}]}}}',
  unknownBackend: '{"version":1,"objects":{"A":{"members":[{"name":"m","kind":"method","signature":"m","unsupportedByDefaultIn":["webkit"]}]}}}',
  noSignature: '{"version":1,"objects":{"A":{"members":[{"name":"m","kind":"method"}]}}}',
};
row("load", { name: "emptyRoot", ...loaded(loadBrowserApiManifest("")) });
row("load", { name: "missingRoot", ...loaded(loadBrowserApiManifest(`${scratch}/none`)) });
mkdirSync(`${scratch}/noFile`, { recursive: true });
row("load", { name: "noFile", ...loaded(loadBrowserApiManifest(`${scratch}/noFile`)) });
mkdirSync(`${scratch}/directory/api.json`, { recursive: true });
row("load", { name: "directory", ...loaded(loadBrowserApiManifest(`${scratch}/directory`)) });
for (const [name, text] of Object.entries(texts)) {
  mkdirSync(`${scratch}/${name}`, { recursive: true });
  writeFileSync(`${scratch}/${name}/api.json`, text);
  row("load", { name, text, ...loaded(loadBrowserApiManifest(`${scratch}/${name}`)) });
}

const requires = (name: string, requiresCapabilities: string[], more = {}) => ({ name, kind: "method", signature: `${name}()`, requiresCapabilities, ...more });
const synthetic = {
  version: 1,
  objects: {
    Tab: {
      members: [
        { name: "plain", kind: "property", signature: "plain" },
        { name: "notIab", kind: "method", signature: "notIab()", unsupportedByDefaultIn: ["iab"], command: "c", documented: false },
        { name: "nowhere", kind: "method", signature: "nowhere()", unsupportedByDefaultIn: ["iab", "extension", "cdp"] },
        requires("browserShared", ["browser:shared"]),
        requires("tabShared", ["tab:shared"]),
        requires("shared", ["shared"]),
        requires("both", ["browser:shared", "tab:shared"]),
        requires("none", []),
        requires("noScope", [":shared"]),
        requires("otherScope", ["page:shared"]),
        requires("emptyId", ["browser:"]),
        requires("twoColons", ["tab:a:b"]),
        { name: "someDeclared", kind: "method", signature: "someDeclared()", declarations: [
          { signature: "a", unsupportedByDefaultIn: ["iab"] }, { signature: "b", requiresCapabilities: ["tab:shared"] }, { signature: "c", unsupportedByDefaultIn: ["cdp"], documented: false }] },
        { name: "noneDeclared", kind: "method", signature: "noneDeclared()", declarations: [{ signature: "a", unsupportedByDefaultIn: ["iab", "cdp", "extension"] }] },
        { name: "emptyDeclared", kind: "method", signature: "emptyDeclared()", declarations: [] },
        requires("declaredBehind", ["tab:shared"], { declarations: [{ signature: "a" }] }),
        { name: "twice", kind: "method", signature: "first" },
        { name: "twice", kind: "method", signature: "second", unsupportedByDefaultIn: ["cdp"] },
      ],
    },
    Empty: {},
    Other: { members: [{ name: "plain", kind: "method", signature: "plain()" }] },
  },
};
const shipped = JSON.parse(readFileSync(`${packages}/browser-use-plugin/docs/api.json`, "utf8"));
row("manifests", { synthetic, shipped });
const manifests: Record<string, any> = { fallback, synthetic, shipped };

const capabilities = [
  {},
  { browser: [{ id: "shared", description: "d" }] },
  { tab: [{ id: "shared", description: "d" }] },
  { browser: [{ id: "shared", description: "d" }, { id: "page:shared", description: "d" }], tab: [{ id: "shared", description: "d" }, { id: "a:b", description: "d" }] },
  { browser: [{ id: "", description: "d" }, { id: ":shared", description: "d" }], tab: [] },
];
const overrides = [
  undefined,
  { "Tab.plain": false, "Tab.nowhere": true, "Tab.unknown": false, "Tab.shared": null, "PlaywrightAPI.waitForTimeout": false, "BrowserUser.claimTab": true },
];
const descriptors = ["iab", "extension", "cdp"].flatMap((type) =>
  capabilities.flatMap((capability) =>
    overrides.map((apiSupportOverrides) => ({
      id: `${type}:1`, generation: 1, type, name: type, capabilities: capability, ...(apiSupportOverrides ? { apiSupportOverrides } : {}),
    })),
  ),
);
row("descriptors", { descriptors });
const pairs = (manifest: any): [string, string][] => [
  ...Object.entries<any>(manifest.objects).flatMap(([object, { members }]) => (members ?? []).map((m: any) => [object, m.name] as [string, string])),
  ["Tab", "unknown"], ["Nothing", "plain"], ["constructor", "name"], ["Tab", "toString"],
];
const bits = (values: boolean[]) => values.map((value) => (value ? "1" : "0")).join("");
const answers = (policy: any, manifest: any) => ({
  known: bits(pairs(manifest).map(([object, name]) => policy.isKnown(object, name))),
  supports: bits(pairs(manifest).map(([object, name]) => policy.supports(object, name))),
  members: [...Object.keys(manifest.objects), "Nothing", "constructor"].map((object) =>
    policy.supportedMembers(object).map((m: any) => (m.declarations ? [m.name, ...m.declarations.map((d: any) => d.signature)] : m.name)),
  ),
});
for (const [name, manifest] of Object.entries(manifests)) {
  row("pairs", { manifest: name, pairs: pairs(manifest) });
  descriptors.forEach((descriptor, index) => row("policy", { manifest: name, descriptor: index, ...answers(new BrowserApiPolicy(manifest, descriptor), manifest) }));
}
row("supportedWhole", { descriptor: 6, value: new BrowserApiPolicy(synthetic, descriptors[6]).supportedMembers("Tab") });
const moved = new BrowserApiPolicy(synthetic, descriptors[6]);
moved.updateDescriptor(descriptors[21]);
row("updated", { from: 6, to: 21, ...answers(moved, synthetic) });

// The names that the proxy leaves visible, asked in four ways.
const names = ["plain", "notIab", "nowhere", "tabShared", "someDeclared", "unknown", "inner"];
for (const descriptor of [0, 1, 14])
  for (const hideUnknown of [undefined, false, true]) {
    const target: any = Object.fromEntries(names.map((name) => [name, name]));
    const proxy = createBrowserApiProxy(target, "Tab", new BrowserApiPolicy(synthetic, descriptors[descriptor]), hideUnknown === undefined ? undefined : { hideUnknown });
    row("visible", {
      descriptor, hideUnknown: hideUnknown === true, names,
      has: bits(names.map((name) => name in proxy)),
      get: bits(names.map((name) => proxy[name] !== undefined)),
      own: bits(names.map((name) => Object.getOwnPropertyDescriptor(proxy, name) !== undefined)),
      keys: bits(names.map((name) => Object.keys(proxy).includes(name))),
    });
  }

writeFileSync(`${import.meta.dir}/browser_manifest_probe.out`, `${lines.join("\n")}\n`);
console.log(`browser_manifest_probe: ${lines.length} lines`);
