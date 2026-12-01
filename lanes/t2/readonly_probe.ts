// Differential table for the read-only Bash policy (bash_semantics.rs and the
// bash_readonly_policy_* files): per row the original's isRuntimeReadOnlyBashCommand (no
// context), isSimpleReadOnlyBashCommand, isSearchOrReadBashCommand (search, read, list) and
// hasBestEffortWritePattern, as six 0/1 digits.
// Rows: every command prefix of the policy tables (READONLY_COMMAND_POLICIES keys, the git
// subcommands, the multi-word commands, READONLY_ALLOW_ANY_ARG_COMMANDS, in that order) followed
// by every suffix of READONLY_SUFFIXES, then every line of READONLY_CASES (both blocks are read
// from crates/zc-core/src/tool/handlers/bash_semantics.rs, so both sides use one list).
// Prints the row count and FNV-1a 32 over the row codes joined by "|".
// Run: ./x js lanes/t2/readonly_probe.ts [--rows]
import { readFileSync } from "node:fs";
const H = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/src/tool/handlers";
const sem = await import(`${H}/bash-semantics.ts`);
const cmds = await import(`${H}/bash-readonly-policy-commands.ts`);
const RUST = "/path/to/polybius-dev/Rust-Port/crates/zc-core/src/tool/handlers/bash_semantics.rs";

function decodeLine(line: string): string {
  let out = "";
  for (let i = 0; i < line.length; i++) {
    const c = line[i];
    if (c === "\\" && i + 1 < line.length) {
      const simple: Record<string, string> = { "\\": "\\", n: "\n", t: "\t", s: " " };
      if (line[i + 1] in simple) { out += simple[line[i + 1]]; i++; continue; }
    }
    out += c;
  }
  return out;
}

function block(name: string): string[] {
  const src = readFileSync(RUST, "utf8");
  const open = `${name}: &str = r##"`;
  const start = src.indexOf(open) + open.length;
  const end = src.indexOf('"##;', start);
  return src.slice(start, end).split("\n").filter((l) => l.length > 0).map(decodeLine);
}

export function inputs(): string[] {
  const prefixes = [
    ...cmds.READONLY_COMMAND_POLICIES.keys(),
    ...cmds.GIT_READONLY_SUBCOMMAND_POLICIES.keys(),
    ...cmds.READONLY_MULTIWORD_COMMAND_POLICIES.keys(),
    ...cmds.READONLY_ALLOW_ANY_ARG_COMMANDS,
  ];
  const rows: string[] = [];
  const suffixes = ["", ...block("READONLY_SUFFIXES")];
  for (const p of prefixes) for (const s of suffixes) rows.push(p + s);
  rows.push(...block("READONLY_CASES"));
  return rows;
}

function fnv(s: string): string {
  let h = 0x811c9dc5;
  for (let i = 0; i < s.length; i++) {
    h ^= s.charCodeAt(i);
    h = Math.imul(h, 0x01000193) >>> 0;
  }
  return (h >>> 0).toString(16).padStart(8, "0");
}

const b = (v: boolean) => (v ? "1" : "0");
const rows = inputs();
const codes: string[] = [];
for (let i = 0; i < rows.length; i++) {
  const c = sem.isSearchOrReadBashCommand(rows[i]);
  const code = b(sem.isRuntimeReadOnlyBashCommand(rows[i])) + b(sem.isSimpleReadOnlyBashCommand(rows[i])) + b(c.isSearch) + b(c.isRead) + b(c.isList) + b(sem.hasBestEffortWritePattern(rows[i]));
  codes.push(code);
  if (process.argv.includes("--rows")) console.log(`${i}\t${code}\t${JSON.stringify(rows[i])}`);
}
console.log(`rows ${rows.length} combined ${fnv(codes.join("|"))}`);
