// Lane t23 run 24: runtime-subagents/index.ts of the ORIGINAL. Pure: no file is read.
// Rows { kind: "parse", name, documents, state, answer }: parseRuntimeSubagentConfig, and
// { kind: "snapshot", name, snapshot, answer }: subagentProfilesFromSnapshot.
// Printed: one line. Run: HOME=$PWD/lanes/t23/scratch/home ./x js lanes/t23/runtime_subagents_probe.ts
import { writeFileSync } from "node:fs";

const PACKAGES = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const REPO = "/path/to/polybius-dev/Rust-Port";
if (process.cwd() !== REPO) throw new Error("run from Rust-Port");
const { parseRuntimeSubagentConfig, subagentProfilesFromSnapshot } = await import(`${PACKAGES}/bootstrap/src/runtime-subagents/index.ts`);

const LOG: string[] = [];
const add = (row: unknown) =>
  LOG.push(JSON.stringify(row).replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`));

const text = (name: string, more = "", body = "Prompt") => `---\nname: ${name}\ndescription: Does ${name}\n${more}---\n${body}`;
type Document = { content: string; path: string; namespace?: string; source: "user" | "project" };
const user = (content: string, path = "/user/agents/a.md", namespace?: string): Document => ({ content, path, source: "user", ...(namespace === undefined ? {} : { namespace }) });
const project = (content: string, path = "/project/agents/a.md", namespace?: string): Document => ({ content, path, source: "project", ...(namespace === undefined ? {} : { namespace }) });
const selection = { providerId: "local", modelId: "m1" };
const high = { ...selection, options: { reasoningLevel: "high" } };
const plain = { disabledAgentIds: [], builtInModelSelectionOverrides: {}, pluginAgentModelSelectionOverrides: {} };

const cases: [string, Document[], object?][] = [
  ["nothing", []],
  ["namespace", [project(text("review"), "/project/agents/review.md", "tools")]],
  ["namespace-empty", [project(text("review"), "/project/agents/review.md", "")]],
  ["namespace-of-a-user", [user(text("review"), "/user/agents/review.md", "tools")]],
  ["everything-of-a-user", [user(text("a", "permissionMode: bypassPermissions\nmodel: custom:local:m1\nthoughtLevel: high\ntools: Read, Grep\nmaxTurns: 3\nbackground: true\n"))]],
  ["everything-of-a-project", [project(text("a", "permissionMode: bypassPermissions\nmodel: custom:local:m1\nthoughtLevel: high\ntools: Read, Grep\nmaxTurns: 3\nbackground: true\n"))]],
  ["disabled-user", [user(text("a")), user(text("b"))], { disabledAgentIds: ["user:user:a"] }],
  ["disabled-user-capitals", [user(text("Reviewer"))], { disabledAgentIds: ["user:user:reviewer"] }],
  ["disabled-project-stays", [project(text("a"))], { disabledAgentIds: ["user:user:a", "project:project:a"] }],
  ["disabled-bare-name-of-a-namespace", [user(text("a"), "/user/agents/a.md", "tools")], { disabledAgentIds: ["user:user:a"] }],
  ["disabled-whole-name-of-a-namespace", [user(text("a"), "/user/agents/a.md", "tools")], { disabledAgentIds: ["user:user:tools/a"] }],
  ["same-name-twice", [user(text("a", "", "first")), project(text("a", "", "second"))]],
  ["no-front-matter", [user("just text"), user(text("b"), "/user/agents/b.md")]],
  ["no-description", [user("---\nname: a\n---\nPrompt")]],
  ["bad-memory-keeps-the-profile", [user(text("a", "memory: elsewhere\n"))]],
  ["bad-memory-with-a-namespace", [project(text("a", "memory: elsewhere\n"), "/project/agents/a.md", "tools")]],
  ["bad-servers", [user(text("a", "mcpServers: 3\n"))]],
  ["diagnostics-in-order", [user("one", "/user/agents/1.md"), project(text("two", "memory: x\n"), "/project/agents/2.md"), user("three", "/user/agents/3.md")]],
  ["overrides", [user(text("a"))], { builtInModelSelectionOverrides: { "general-purpose": selection, Explore: high }, pluginAgentModelSelectionOverrides: { "plugin:p:a": high, "plugin:b:a": selection } }],
  ["overrides-without-documents", [], { builtInModelSelectionOverrides: { Explore: selection } }],
];
for (const [name, documents, more] of cases) {
  const state = { ...plain, ...(more ?? {}) };
  add({ kind: "parse", name, documents, state, answer: parseRuntimeSubagentConfig({ documents, state } as never) });
}

const profile = { name: "a", description: "Does a", source: "user", systemPrompt: "Prompt" };
const snapshots: [string, object][] = [
  ["fallback", { kind: "built-in-fallback" }],
  ["ready-empty", { kind: "ready", profiles: [], builtInModelSelectionOverrides: {}, pluginAgentModelSelectionOverrides: {} }],
  ["ready", { kind: "ready", profiles: [profile, { ...profile, name: "b", source: "project" }], builtInModelSelectionOverrides: { Explore: high }, pluginAgentModelSelectionOverrides: { "plugin:p:a": selection } }],
];
for (const [name, snapshot] of snapshots)
  add({ kind: "snapshot", name, snapshot, answer: subagentProfilesFromSnapshot(snapshot as never) });
writeFileSync(`${REPO}/lanes/t23/runtime_subagents_probe.out`, `${LOG.join("\n")}\n`);
console.log(`${LOG.length} rows`);
