// What the original's custom command adapter answers for a fixed scratch tree.
// Run: HOME=$PWD/lanes/t20/scratch/home ./x js lanes/t20/commands_probe.ts
// Replayed by crates/zc-adapters/src/commands/index.rs, which builds the same tree.
// Paths print with the scratch root as <root>. Diagnostics print sorted (their order follows
// readdir, the file system's order) with keys in the Rust struct's order.
import { mkdirSync, writeFileSync, existsSync, renameSync, symlinkSync } from "node:fs";
import { dirname, join } from "node:path";
import { createNodeCustomCommandAdapter } from "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/adapters/src/commands/index.ts";
import { resolveDefaultCustomCommandRoots } from "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/adapters/src/commands/roots.ts";

const base = join(process.cwd(), "lanes/t20/scratch");
const root = join(base, "commands");
if (existsSync(root)) renameSync(root, join(base, `commands-old-${Date.now()}`));
mkdirSync(root, { recursive: true });

function ascii(s: string): string {
  return s.replace(/[\u0080-\uffff]/g, (c) => "\\u" + c.charCodeAt(0).toString(16).padStart(4, "0"));
}
// A run of 100 or more "x" prints as x*<count>, so that the fixture stays short.
const clean = (s: string) =>
  ascii(s.split(root).join("<root>")).replace(/x{100,}/g, (run) => `x*${run.length}`);
function put(path: string, content: string) {
  const full = join(root, path);
  mkdirSync(dirname(full), { recursive: true });
  writeFileSync(full, content);
}

// The tree (the Rust test writes the same list).
const files: [string, string][] = [
  ["home/.zcodium/commands/hello.md", "---\ndescription: \"Say hello\"\nallowed-tools: [Read, Bash, ]\nmodel: fast\nargument-hint: <name>\ndisable-noninteractive: Yes\nskills: a,b\ncolor: red\n  indented: skipped\n# comment\nnot a pair\n---\n\nHello $ARGUMENTS\n"],
  ["home/.agents/commands/hello.md", "Duplicate hello\n"],
  ["home/.agents/commands/agent-only.md", "\ufeff# Agent only heading\nbody\n"],
  ["proj/.git/HEAD", "ref: refs/heads/main\n"],
  ["proj/.zcode/commands/git/commit.md", "## - Commit the work\n\nMore text\n"],
  ["proj/.zcode/commands/Bad Name.md", "bad\n"],
  ["proj/.zcode/commands/empty.md", "---\ndescription: ''\n---\n"],
  ["proj/.zcode/commands/blank.md", "---\nmodel: x\n---\n   \n\n"],
  ["proj/.zcode/commands/UPPER.MD", "Upper case extension\n"],
  ["proj/.zcode/commands/notes.txt", "not a command\n"],
  ["proj/.agents/commands/quoted.md", "---\ndescription: ' quoted '\n---\nbody\n"],
  ["proj/.agents/commands/disabled.md", "Disabled one\n"],
  ["proj/pkg/.zcode/commands/deep.md", "* Deep command\n"],
  ["proj/pkg/.zcode/commands/long.md", `${"x".repeat(1100)}\n`],
  ["other/.zcode/commands/tool.md", "---\ndescription: Other tool\n---\nTool body text that is long enough\n"],
  ["shared/linked.md", "Linked through a directory link\n"],
];
for (const [path, content] of files) put(path, content);
symlinkSync(join(root, "shared"), join(root, "proj/.agents/commands/shared"));
symlinkSync(join(root, "missing"), join(root, "proj/.agents/commands/dangling.md"));

const options = {
  homeDirectory: join(root, "home"),
  additionalDirectories: [join(root, "other"), join(root, "proj/pkg"), join(root, "other")],
  extraRoots: ["~/extra", "rel/extra"],
  disabledPaths: [join(root, "proj/.agents/commands/disabled.md")],
};
const cwd = join(root, "proj/pkg");

const roots = await resolveDefaultCustomCommandRoots(cwd, options);
for (const r of roots) console.log(`root\t${clean(JSON.stringify(r))}`);

const ORDER = ["code", "severity", "message", "path", "commandName"];
const adapter = createNodeCustomCommandAdapter(options);
const outcome = await adapter.discoverCommands({ workingDirectory: cwd });
for (const c of outcome.commands) console.log(`command\t${clean(JSON.stringify(c))}`);
const diagnostics = outcome.diagnostics
  .map((d) => {
    const ordered: Record<string, unknown> = {};
    for (const key of ORDER) if ((d as Record<string, unknown>)[key] !== undefined) ordered[key] = (d as Record<string, unknown>)[key];
    return clean(JSON.stringify(ordered));
  })
  .sort();
for (const d of diagnostics) console.log(`diagnostic\t${d}`);
console.log(`total\t${outcome.totalDiscovered}`);

const loads: [string, number | undefined][] = [["hello", undefined], ["/GIT:COMMIT", 10], ["agent-only", undefined], ["nope", undefined], ["other/tool", 0]];
for (const [name, maxBytes] of loads) {
  try {
    const content = await adapter.loadCommand({ name, maxBytes, workingDirectory: cwd });
    const { metadata, ...rest } = content;
    console.log(`load\t${name}\t${clean(JSON.stringify({ name: metadata.name, ...rest }))}`);
  } catch (error) {
    console.log(`load\t${name}\terror ${(error as Error).message}`);
  }
}
