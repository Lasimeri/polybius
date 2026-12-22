// Lane t23 run 3: the ORIGINAL's NodeContextSourceAdapter.resolveContextSources over small trees.
// One JSON array per line: [case, {tree, request, env}, snapshot]. `<root>` is the case's
// directory, `<host>` a fact of this machine (system version, node version, today's date), the
// git facts are left out (git_snapshot has its own record).
// Run: ./x js --preload ./lanes/t3/sea_stub.ts lanes/t23/context_source_probe.ts
// (writes lanes/t23/context_source_probe.out)
import { mkdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
const A = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/adapters";
const { createNodeContextSourceAdapter } = await import(`${A}/src/context/index.ts`);
const base = `${process.cwd()}/lanes/t23/scratch/context-${Date.now()}`;
const LOG: string[] = [];
type Tree = Record<string, string>;
const at = (value: unknown, root: string) => JSON.parse(JSON.stringify(value).replaceAll("<root>", root));
let n = 0;
const run = async (name: string, tree: Tree, request: Record<string, unknown> = {}, env: Record<string, string> = {}) => {
  const root = `${base}/${n++}`;
  mkdirSync(join(root, "p"), { recursive: true });
  for (const [path, text] of Object.entries(tree)) {
    mkdirSync(dirname(join(root, path)), { recursive: true });
    writeFileSync(join(root, path), text);
  }
  const spec = { tree, request: { workingDirectory: "<root>/p", ...request }, env: { HOME: "<root>/home", ...env } };
  const snapshot = await createNodeContextSourceAdapter({ env: at(spec.env, root) }).resolveContextSources(at(spec.request, root));
  for (const key of Object.keys(snapshot.envInfo)) if (/^(isGit|git|recent)/.test(key)) delete snapshot.envInfo[key];
  if (!request.envInfo) { snapshot.envInfo.osVersion = "<host>"; snapshot.envInfo.nodeVersion = "<host>"; }
  if (!request.currentDate) snapshot.currentDate = /^\d{4}-\d\d-\d\d$/.test(snapshot.currentDate) ? "<host>" : "WRONG FORM";
  LOG.push(JSON.stringify([name, spec, JSON.parse(JSON.stringify(snapshot).replaceAll(root, "<root>"))]));
};
const git = { "p/.git/HEAD": "ref: refs/heads/main\n" };
const pkg = (value: unknown) => ({ ...git, "p/package.json": typeof value === "string" ? value : JSON.stringify(value) });
await run("empty root", git);
await run("node, scripts in order", { ...pkg({ name: "x", scripts: { test: "vitest", build: "tsc", "1": "one" } }), "p/pnpm-lock.yaml": "", "p/Makefile": "", "p/Dockerfile": "" });
await run("node, no scripts", { ...pkg({}), "p/yarn.lock": "", "p/package-lock.json": "" });
await run("node, scripts null", pkg({ scripts: null }));
await run("node, scripts text", pkg({ scripts: "x" }));
await run("node, null", pkg("null"));
await run("node, broken", { ...pkg("{"), "p/requirements.txt": "", "p/bun.lockb": "" });
await run("node, byte order mark", pkg("\ufeff{\"scripts\":{\"a\":\"b\"}}"));
for (const file of ["requirements.txt", "pyproject.toml", "setup.py", "Pipfile", "Cargo.toml", "go.mod", "pom.xml", "build.gradle", "build.gradle.kts"]) await run(`marker ${file}`, { ...git, [`p/${file}`]: "" });
await run("first marker wins", { ...git, "p/Cargo.toml": "", "p/go.mod": "", "p/setup.py": "", "p/package-lock.json": "", "p/docker-compose.yaml": "", "p/docker-compose.yml": "" });
await run("a directory is no marker", { ...git, "p/package.json/x": "", "p/go.mod": "" });
await run("root above", { ".git": "gitdir: elsewhere\n", "Cargo.toml": "", "p/a/b/x": "" }, { workingDirectory: "<root>/p/a/./b/" });
await run("shell", git, {}, { SHELL: "/usr/bin/zsh" });
await run("shell with a slash", git, {}, { SHELL: "/usr/bin/fish/" });
await run("shell is the root", git, {}, { SHELL: "/" });
await run("shell empty", git, {}, { SHELL: "", ComSpec: "x" });
await run("ComSpec", git, {}, { ComSpec: "/c/cmd.exe", COMSPEC: "/c/other" });
await run("COMSPEC", git, {}, { COMSPEC: "/c/other" });
await run("shell name given", git, { effectiveShellDisplayName: "bash (login)" }, { SHELL: "/usr/bin/zsh" });
await run("facts given", { ...git, "p/Cargo.toml": "" }, { currentDate: "2026-01-02", envInfo: { cwd: "/w", platform: "plan9", shell: "rc", osVersion: "4", nodeVersion: "v0" }, projectContext: { type: "go" } });
const agents = { ...git, "home/.zcodium/AGENTS.md": "user rules\n", "p/AGENTS.md": "project rules\n", "p/OTHER.md": "other\n" };
await run("no instructions asked", agents);
await run("instructions", agents, { userInstructions: { workingDirectory: "<root>/p" } });
await run("instructions cut", agents, { userInstructions: { workingDirectory: "<root>/p", maxBytes: 4 } });
await run("instructions, other names", agents, { userInstructions: { workingDirectory: "<root>/p", priorityFiles: ["MISSING.md", "OTHER.md"] } });
await run("instructions from the root", { ...agents, "p/a/b/x": "" }, { workingDirectory: "<root>/p/a/b", userInstructions: { workingDirectory: "<root>/p/a/b" } });
await run("instructions stop at the given root", { ...agents, "p/a/b/x": "" }, { workingDirectory: "<root>/p/a/b", userInstructions: { workingDirectory: "<root>/p/a/b", projectRoot: "<root>/p/a" } });
await run("instructions, one file twice", { ...agents, ".git": "" }, { workingDirectory: "<root>/home/.zcodium", userInstructions: { workingDirectory: "<root>/home/.zcodium" } });
await run("instructions, USERPROFILE", agents, { userInstructions: { workingDirectory: "<root>/p" } }, { HOME: " ", USERPROFILE: " <root>/home " });
writeFileSync(`${process.cwd()}/lanes/t23/context_source_probe.out`, LOG.join("\n").replaceAll("\ufeff", "\\ufeff") + "\n");
console.log(`${LOG.length} rows written`);
process.exit(0);
