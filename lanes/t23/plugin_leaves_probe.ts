// Lane t23 run 7: the ORIGINAL's adapters/src/plugins/{version-compare, source-errors,
// mcp-official-auth, helpers, markdown-frontmatter, github-archive-source (its pure part),
// zip-source (its pure part)}.ts. One JSON array per line: [function, input, result]; a thrown
// error is { error: message }; an absent result is null.
// Run: ./x js lanes/t23/plugin_leaves_probe.ts  (writes lanes/t23/plugin_leaves_probe.out)
import { writeFileSync } from "node:fs";
const SRC = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/adapters/src/plugins";
const versions = await import(`${SRC}/version-compare.ts`);
const errors = await import(`${SRC}/source-errors.ts`);
const auth = await import(`${SRC}/mcp-official-auth.ts`);
const helpers = await import(`${SRC}/helpers.ts`);
const frontmatter = await import(`${SRC}/markdown-frontmatter.ts`);
const github = await import(`${SRC}/github-archive-source.ts`);
const zip = await import(`${SRC}/zip-source.ts`);
const LOG: string[] = [];
const row = (name: string, input: unknown, run: () => unknown) => {
  let result: unknown;
  try {
    result = run() ?? null;
  } catch (error) {
    result = { error: (error as Error).message };
  }
  LOG.push(JSON.stringify([name, input, result]));
};

const VERSIONS = [null, "", "1.0.0", "1.0.1", "v1.0", "1", "2.0.0-beta.1", "2.0.0", "release-3.4.5-x", "main", "abc", "0.0.0", "1.0.0+build", " 1.0.0 "];
for (const installed of VERSIONS)
  for (const latest of VERSIONS)
    row("comparePluginVersions", [installed, latest], () => versions.comparePluginVersions({ installed: installed ?? undefined, latest: latest ?? undefined }));
for (const [installedVersion, installedSha, latestVersion, latestSha] of [
  ["1.0.0", "a", "1.0.0", "b"], ["1.0.0", "a", "1.1.0", "a"], [null, "a", "1.0.0", "b"], ["1.0.0", "a", null, "a"], ["1.0.0", "a", null, "b"],
  ["1.0.0", null, null, "b"], ["1.0.0", "", null, "b"], ["1.0.0", "a", null, null], [null, null, null, null], ["1.0.0", "a", "", "b"],
] as (string | null)[][])
  row("comparePluginUpdate", [installedVersion, installedSha, latestVersion, latestSha], () =>
    versions.comparePluginUpdate({ installedVersion: installedVersion ?? undefined, installedSha: installedSha ?? undefined, latestVersion: latestVersion ?? undefined, latestSha: latestSha ?? undefined }));

const SOURCES = [
  "https://user:secret@example.test/a/b.git", "https://example.test", " https://example.test/a b ", "git@example.test:a/b.git", "user:pw@example.test:a/b", "user:pw@", "plain text",
  "ssh://git:pw@example.test:22/x", "HTTPS://U:P@EXAMPLE.test/x?token=1#frag", "", "c:/a@b", "file:///a/b", "a:b c@d",
];
for (const source of SOURCES) row("redactPluginSource", source, () => errors.redactPluginSource(source));
for (const [source, reason] of [
  ["https://u:p@example.test/x.git", null], ["https://example.test/x.git", ""], ["https://example.test/x.git", "clone of https://u:p@example.test/x.git, failed"],
  ["x", "see user:pw@example.test:a/b and (https://u:p@h.test/x) or <ftp://a:b@c.test/y>"], ["x", "no url 12:30 a@b"], ["x", "x https://u:p@ y http:///z"],
] as [string, string | null][]) {
  row("createGitUnavailableError", [source, reason], () => {
    const error = errors.createGitUnavailableError(source, reason ?? undefined);
    return [error.message, error.name, errors.getPluginSourceDiagnosticCode(error)];
  });
  row("createArchiveFetchError", [source, reason ?? "boom"], () => {
    const error = errors.createArchiveFetchError(source, new Error(reason ?? "boom"));
    return [error.message, error.name, errors.getPluginSourceDiagnosticCode(error), (error.cause as Error).message];
  });
}

for (const value of [
  null, 1, "zcode_official", [], {}, { type: "zcode-official" }, { type: "ZCODE_OFFICIAL", provider: "jwt_token" }, { type: "zcode_official" }, { type: null }, { type: 5 }, { type: ["a", 1] }, { type: {} },
  { type: "zcode_official", provider: null }, { type: "zcode_official", provider: "x" }, { type: "zcode_official", provider: "jwt_token" }, { type: "zcode_official", provider: "jwt_token", extra: 1 },
]) row("parseZCodeOfficialAuth", value, () => auth.parseZCodeOfficialAuth(value, "srv"));
row("buildOfficialProvenance", ["k", "p@m"], () => auth.buildOfficialProvenance({ mcpKey: "k", pluginId: "p@m" }));

for (const [root, path] of [
  ["/r/a", "b"], ["/r/a", "./b/../c"], ["/r/a", ".."], ["/r/a", "../a"], ["/r/a", "../ab"], ["/r/a", "../a/b"], ["/r/a", "/r/a/b"], ["/r/a", ""], ["/r/a", "."], ["/r/a", "..b"], ["/r/a", "b/..c"], ["/r/a", "b../c"], ["/r/a", "b/c../d"],
  ["/r/a", "b/../../a/x"], ["/r/a/", "x/"], ["/", "x"], ["/r/a", "x//y"], ["/r/a", "...", ], ["/r/a", "x y"],
]) row("resolveInside", [root, path], () => helpers.resolveInside(root, path));
for (const id of ["a@b", "a b@c/d", "A_1.2-3@x", "\u00e9t\u00e9@m", "\ud83d\ude00@m", "../x"]) row("sanitizePluginId", id, () => helpers.sanitizePluginId(id));
for (const value of ["x", ["a", 1, "b", null], {}, 3, null, []]) row("parsePathList", value, () => helpers.parsePathList(value));
for (const [message, cleanup] of [["first", "second"], ["first", null]]) row("appendPluginSourceCleanupError", [message, cleanup], () =>
  helpers.appendPluginSourceCleanupError(new Error(message as string), cleanup === null ? undefined : new Error(cleanup as string)).message);

for (const text of [
  "", "no frontmatter", "---\nname: a\n---\nbody", "---\nname: a", "--- \nname: \"q\"\ndescription: 'x y' \n ---\n", "\ufeff---\r\nname: crlf\r\ndescription: d\r\n---\r\n",
  "---\nname: a\nname: b\n---\n", "---\ndescription: >\n  one\n  two\n\n  three\nname: z\n---\n", "---\ndescription: |-\n    one\n      two\n\n    three\nname: z\n---\n", "---\ndescription: >+\n\n---\n",
  "---\n# comment\nname:\ndescription: \"\"\n---\n", "---\n  name: indented\n---\n", "---\nname : spaced\n: x\nnovalue\n---\n", "---\nname: a: b # c\n---\n", "---\nname: \"\n---\n", "---\nname: '\n---\n",
  "---\ndescription: >\nname: next\n---\n", "---\ndescription: |\n\tone\n\t two\n---\n", "---\ndescription: >-\n  a\n   b\n c\n---\n", "----\nname: a\n---\n", "---\nname: a\n---", "\n---\nname: a\n---\n", "---\nconstructor: a\nname: b\n---\n",
  "---\ndescription: |\n  \"quoted\"\n---\n", "---\ndescription: > \n  folded\n---\n", "---\ndescription: >2\n  folded\n---\n", "---\nname:\u00a0nb\u00a0\n---\n",
]) row("parseMarkdownFrontmatter", text, () => frontmatter.parseMarkdownFrontmatter(text));

for (const url of [
  "https://github.com/a/b", "https://github.com/a/b.git", "https://www.github.com/a/b/", "http://github.com/a/b", "https://GITHUB.com/A/B", "https://github.com/a", "https://github.com/a/b/c", "https://u@github.com/a/b", "https://github.com/a/b?x=1",
  "https://github.com/a/b?", "https://github.com/a/b#x", "https://github.com/a/.git", "https://github.com/a/..git", "https://github.com/a/%20b", "https://github.com:443/a/b", "https://github.com:444/a/b", "https://example.test/a/b", "a/b", "git@github.com:a/b.git",
  "https://github.com//a//b", "https://github.com/a/b.git.git",
]) row("parsePublicGitHubRepositoryUrl", url, () => github.parsePublicGitHubRepositoryUrl(url));
for (const pin of [null, "", "  ", " v1 ", "feature/x y", "a+b&c", "\u00e9"]) row("buildGitHubArchiveUrl", pin, () => github.buildGitHubArchiveUrl({ owner: "o", repo: "r" }, pin ?? undefined));
row("shouldFallback", "requires-git", () => github.shouldFallbackGitHubArchiveToGit(new github.GitHubArchiveRequiresGitError("because")));
row("requiresGitMessage", "because", () => new github.GitHubArchiveRequiresGitError("because").message);
for (const status of [401, 403, 404, 400, 500, null]) row("shouldFallback", ["download", status], () => github.shouldFallbackGitHubArchiveToGit(new zip.PluginZipDownloadError("m", "u", status ?? undefined)));
for (const message of ["Plugin zip entry symlinks are not supported: x", "x Unsupported plugin zip entry type: y", "UNSUPPORTED PLUGIN ZIP ENTRY TYPE", "other"]) row("shouldFallback", ["message", message], () => github.shouldFallbackGitHubArchiveToGit(new Error(message)));

for (const source of [null, "x", [], { source: "url" }, { source: "url", type: "zip", url: "u" }, { source: "url", type: "zip", url: "u", sha256: "ABC" }, { source: "url", type: "tar", url: "u", sha256: "ABC" }, { source: "git", type: "zip", url: "u", sha256: "ABC" }])
  row("readZipPluginSourceSha256", source, () => zip.readZipPluginSourceSha256(source));

writeFileSync(`${process.cwd()}/lanes/t23/plugin_leaves_probe.out`, LOG.join("\n") + "\n");
console.log(`${LOG.length} rows`);
