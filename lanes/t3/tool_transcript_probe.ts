// Prints what the original buildToolTranscriptProjection answers (title and summary rows of a
// tool row) for one call of every tool the chat screen offers and for the edge cases of the
// generic summary. The rows are pinned in crates/zc-tui/src/app_tool_transcript.rs.
// Run: ./x js lanes/t3/tool_transcript_probe.ts
import { buildToolTranscriptProjection } from "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/tui/src/app-tool-transcript.ts";

const long = "word ".repeat(30);
const rows: [string, unknown, string | undefined][] = [
  ["Bash", { command: "ls   -la\n  /w", description: "List files", timeout: 5000, run_in_background: true, env: { set: { A: "1", B: "2" }, unset: ["C"] } }, "/w"],
  ["Bash", { command: "echo hi", argv: { file: "/bin/echo", args: ["a", "b"] }, cwd: "/w/sub" }, "/w"],
  ["Bash", { description: "only a description" }, "/w"],
  ["Read", { file_path: "/w/src/a.rs", offset: 10, limit: 20 }, "/w"],
  ["Read", { file_path: "/elsewhere/b.txt", pages: "1-2" }, "/w"],
  ["Read", {}, "/w"],
  ["Write", { file_path: "/w/new.txt", content: "hello\nworld" }, "/w"],
  ["Edit", { file_path: "/w/src/a.rs", old_string: "a", new_string: "bb", replace_all: true }, "/w"],
  ["Edit", { file_path: "relative/c.rs", old_string: "x", new_string: "y" }, "/w"],
  ["TodoWrite", { todos: [{ content: "write   the\ntests", status: "in_progress" }, { content: "y", status: "pending" }] }, "/w"],
  ["TodoWrite", { todos: [] }, "/w"],
  ["TodoRead", {}, "/w"],
  ["AskUserQuestion", { questions: [{ question: "Which?", header: "Pick", options: [{ label: "a", description: "A" }], multiSelect: false }] }, "/w"],
  ["Agent", { description: "find things", subagent_type: "general-purpose", prompt: "search   the\n tree", run_in_background: true }, "/w"],
  ["Skill", { name: "pdf", args: "x y" }, "/w"],
  ["WebFetch", { url: "https://example.com/a", prompt: "summarize\n  this" }, "/w"],
  ["EnterPlanMode", {}, "/w"],
  ["ExitPlanMode", { plan: "1. do\n2. done" }, "/w"],
  ["ReadSessionContext", { query: "earlier", limit: 5 }, "/w"],
  ["ReplyToChannel", { text: "hello there", channel: "c1" }, "/w"],
  ["SendMessage", { to: "agent-1", message: "hi", api_key: "secret-value", auth_token: "t" }, "/w"],
  ["TaskOutput", { task_id: "t1", block: true, timeout: 1000 }, "/w"],
  ["TaskStop", { task_id: "t1" }, "/w"],
  ["Grep", { pattern: "fn main", path: "/w", glob: "*.rs", output_mode: "content", head_limit: 5, type: "rust" }, "/w"],
  ["Glob", { pattern: "**/*.rs", path: "/w/src" }, "/w"],
  ["Mystery", { a: long, b: [1, 2, 3], c: { x: 1, y: 2 }, d: null, e: true, f: 2.5, g: "more" }, "/w"],
  ["Mystery", { content: "abcdef", old_string: "x".repeat(150), password: 12 }, "/w"],
  ["Mystery", "not an object", "/w"],
];
for (const [name, input, workspace] of rows) {
  const projection = buildToolTranscriptProjection(name, input, workspace);
  console.log(JSON.stringify([name, projection.title ?? null, projection.detailLines]));
}
