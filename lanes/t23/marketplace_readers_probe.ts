// Lane t23 run 8, group A: the pure exported readers of the ORIGINAL's
// adapters/src/plugins/marketplace.ts. One JSON object per line: { fn, args, value } or
// { fn, args, error }; `value` is absent when the result is undefined. Maps are entry lists.
// Masks: SCRATCH (the scratch root; HOME is SCRATCH/home, the working directory SCRATCH/cwd) and
// ICONBASE (the original's built-in icon address, which the port takes as a parameter).
// No network. Run: ./x js lanes/t23/marketplace_readers_probe.ts
import { existsSync, mkdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
const SRC = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/adapters/src/plugins";
const ROOT = "/path/to/polybius-dev/target/t23/probe-scratch/marketplace-readers";
const FILES = ["cwd/market.json", "cwd/market.txt", "cwd/dir/marketplace.json", "home/market.json", "home/dir/x", "cwd/a/b/x"];
for (const file of FILES) {
  const path = join(ROOT, file);
  if (!existsSync(path)) {
    mkdirSync(dirname(path), { recursive: true });
    writeFileSync(path, "{}");
  }
}
process.env.HOME = join(ROOT, "home");
process.chdir(join(ROOT, "cwd"));
const m = await import(`${SRC}/marketplace.ts`);
const iconBase = [...m.parsePluginIconSources([{ name: "a", icon: "a/b.png" }]).values()][0].slice(0, -"a/b.png".length);
const lines: string[] = [];
const mask = (text: string): string => text.split(ROOT).join("SCRATCH").split(iconBase).join("ICONBASE/");
async function row(fn: string, ...args: any[]): Promise<void> {
  const out: any = { fn, args };
  try {
    let value: any;
    if (fn === "applyClaudePluginIcons") value = m[fn](args[0], new Map(args[1]));
    else value = await m[fn](...args);
    if (value instanceof Map) value = [...value.entries()];
    if (fn === "applyClaudePluginIcons") out.same = value === args[0];
    if (value !== undefined) out.value = value;
  } catch (error) {
    out.error = (error as Error).message;
  }
  lines.push(mask(JSON.stringify(out)));
}

for (const input of [
  "", "   ", "https://example.com/marketplace.json", "  https://example.com/m.json  ", "http://example.com/m.json#main",
  "https://example.com/repo.git", "https://example.com/repo.git#v1", "https://example.com/repo.git#", "https://dev.azure.com/o/p/_git/r",
  "https://dev.azure.com/o/p/_git/r#main", "https://github.com/owner/repo", "https://github.com/owner/repo#dev", "https://www.github.com/owner/repo",
  "https://github.com/owner/repo/", "https://github.com/owner/repo/tree/main", "https://github.com/owner", "https://github.com/",
  "https://GitHub.com/owner/repo", "https://github.com/owner/repo.git", "https://github.com/owner/repo.gitx", "https://github.com/owner/repo?x=1",
  "https://", "https://[bad/x", "HTTPS://example.com/x", "https://github.com:8443/owner/repo",
  "git@github.com:owner/repo.git", "git@github.com:owner/repo.git#v2", "user.name@host:path", "git@host:", "a b@host:path", "x@y:z#",
  "./market.json", "./market.txt", "./dir", "dir", "../cwd/dir", "./missing", "../missing.json", "~/market.json", "~/dir", "~", "~missing",
  "~market.json", ROOT + "/cwd/market.json", ROOT + "/cwd/dir/", "/dev/null", "C:\\x", "C:/x", "owner/repo", "owner/repo#main", "owner/repo@v1",
  "owner/repo@v1#main", "owner/repo#a@b", "owner/repo/sub", "owner/repo#", "@owner/repo", "#a/b", "owner/", "/", "owner", "npm:pkg/x", "a:b", "owner/repo#x:y",
]) await row("parseMarketplaceSourceInput", input);

const sha = "a".repeat(64);
await row("parsePluginIconSources", null);
await row("parsePluginIconSources", { name: "a", icon: "a/b.png" });
await row("parsePluginIconSources", [
  null, 1, "x", [], {}, { name: "a" }, { name: " alpha ", icon: " alpha/icon.png " }, { name: "alpha", icon: "alpha/second.png" },
  { name: "Upper", icon: "a/b.png" }, { name: "b", icon: "b.png" }, { name: "c", icon: "/c/c.png" }, { name: "d", icon: "d\\d.png" },
  { name: "e", icon: "e/../e.png" }, { name: "f", icon: "f/E.png" }, { name: "g", icon: "g/g.jpg" }, { name: "h", icon: "h//h.png" },
  { name: "i", icon: "i/i.png", mimeType: "image/png" }, { name: "j", icon: "j/j.png", mimeType: "image/svg+xml" }, { name: "k", icon: "k/k.png", mimeType: 1 },
  { name: "l", icon: "l/l.png", sha256: sha }, { name: "m", icon: "m/m.png", sha256: sha.toUpperCase() }, { name: "n", icon: "n/n.png", sha256: 5 },
  { name: "o", icon: "o/p/q.png" }, { name: "p.q_r-1", icon: "p.q/r_s-1.png" }, { name: "x".repeat(128), icon: "x/x.png" }, { name: "x".repeat(129), icon: "x/x.png" },
  { name: "", icon: "a/a.png" }, { name: "-a", icon: "a/a.png" }, { name: "q", icon: "q/.png" }, { name: "r", icon: "r/a.b.png" }, { name: "s", icon: "s/" + "y".repeat(124) + ".png" },
  { name: "t", icon: "t/" + "y".repeat(125) + ".png" }, { name: "b\n", icon: "b/z.png" }, { name: "u", icon: "u/%2e.png" }, { name: "v", icon: "https://x/y.png" },
]);
const icons = [["a", "https://i/a.png"], ["b", "https://i/b.png"], ["z", ""]];
for (const manifest of [
  { name: "m", plugins: [{ name: "a" }, { name: "b", icon: "own" }, { name: "c" }] }, { plugins: [{ name: "a", icon: "  " }, { name: "b", icon: 5 }, 3, null, "a", { name: 7 }, ["a"]] },
  { plugins: [{ name: "z" }, { name: "c" }] }, { plugins: { a: {} } }, {}, { x: 1, plugins: [{ icon: "", v: 1, name: "a" }], y: 2 }, { plugins: [] },
]) await row("applyClaudePluginIcons", manifest, icons);
await row("applyClaudePluginIcons", { plugins: [{ name: "a" }] }, []);

for (const entry of [
  {}, { publisherType: "official" }, { publisherType: "community" }, { publisherType: "x" }, { displayName: "D" }, { displayName: "  " }, { displayName: " D " }, { displayName: 1 },
  { displayName_i18n: { "zh-CN": "Z", en: "E", bad: 1 } }, { displayName_i18n: {} }, { displayName_i18n: { a: 1 } }, { displayName_i18n: ["a", "b"] }, { displayName_i18n: "x" }, { displayName_i18n: { a: "", 2: "two", 1: "one" } },
  { description_i18n: { en: "E" } }, { icon: "i", category: "c", homepage: "h", privacyPolicy: "p", termsOfService: "t", heroImage: "x" }, { icon: "", category: " ", homepage: null },
  { author: "A" }, { author: " A " }, { author: { name: "N", url: "U" } }, { author: { url: " U " } }, { author: { name: " " } }, { author: 4 }, { author: ["x"] },
  { examplePrompts: ["a", "", "  ", 3, " b "] }, { examplePrompts: [] }, { examplePrompts: "a" }, { examplePrompts_i18n: { en: ["a", "", 3], fr: [], de: "x", it: [1] } }, { examplePrompts_i18n: { fr: [] } },
  { requiresPaidPlan: true }, { requiresPaidPlan: "true" }, { requiresPaidPlan: false },
  { requiresPaidPlan: true, examplePrompts_i18n: { en: ["p"] }, examplePrompts: ["q"], author: { name: "N", url: "U" }, heroImage: "x", category: "c", icon: "i", description_i18n: { en: "d" }, displayName_i18n: { en: "n" }, displayName: "D", publisherType: "official", other: 1 },
]) await row("parseEntryStoreListing", entry);
for (const author of [null, "", " ", "A", " A ", {}, { name: "" }, { name: " N " }, { url: "u" }, { name: 1, url: 2 }, { name: "N", url: "" }, [], ["N"], 5, true]) await row("normalizeAuthorValue", author);
const zip = { source: "url", type: "zip", url: "https://x/y.zip", sha256: "abc" };
for (const source of [
  null, "text", [], {}, { sha: "s" }, { sha: "s", commit: "c" }, { commit: "c" }, { sha: 1, commit: "c" }, { sha: "" , commit: "c" }, { sha: null }, zip, { ...zip, sha: "s" },
  { ...zip, sha256: "" , sha: "s" }, { ...zip, type: "git", sha: "s" }, { ...zip, url: 1, commit: "c" }, { sha256: "abc" },
]) {
  await row("readPluginSourceIdentityPin", source);
  await row("readPluginSourceSha", source);
}
for (const id of ["a@b", "A b/c@d", "../x", "", "\u00e9\ud83d\ude00", "a:b"]) {
  await row("getMarketplaceManifestPath", "/s", id);
  await row("getPluginDataDir", "/s", id);
}
await row("getMarketplaceManifestPath", "rel/", "m");
await row("resolveInstalledPluginRoot", "/s", { installPath: "/none/x", marketplace: "m", name: "n", version: "1" });
await row("resolveInstalledPluginRoot", "/s", { installPath: "", marketplace: "m x", name: "n/y", version: "1+2" });
for (const env of [
  { PATH: "/bin", HOME: "/h" }, { PATH: "/bin", ZCODE_HTTP_PROXY: "http://127.0.0.1:1", ZCODE_NO_PROXY: "localhost" }, { HTTPS_PROXY: "http://127.0.0.1:2", https_proxy: "http://127.0.0.1:3" },
  { ZCODE_CA_CERT_FILE: "/ca.pem", ZCODE_API_KEY: "k", OPENAI_API_KEY: "o" }, {},
]) await row("buildMarketplaceGitEnv", env);
writeFileSync(new URL("./marketplace_readers_probe.out", import.meta.url), lines.join("\n") + "\n");
console.log(`marketplace_readers_probe: ${lines.length} rows written`);
