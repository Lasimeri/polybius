// The command registry rows of the original: for every line of REGISTRY_CASES (read from
// crates/zc-core/src/tool/handlers/bash_command_permission_policy.rs) the rule contents
// createBashPermissionRulePolicy suggests and tool-perf's classifySafeCommandIdentity, as one
// row "<rules joined by ,>|<name>|<count>". Prints the row count and FNV-1a 32 over the rows
// joined by "\n"; --rows prints every row.
// Run: ./x js lanes/t2/registry_probe.ts [--rows]
import { readFileSync } from "node:fs";
const H = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/src/tool/handlers";
const policy = await import(`${H}/bash-command-permission-policy.ts`);
const perf = await import(`${H}/tool-perf.ts`);
const RUST = "/path/to/polybius-dev/Rust-Port/crates/zc-core/src/tool/handlers/bash_command_permission_policy.rs";

function block(name: string): string[] {
  const src = readFileSync(RUST, "utf8");
  const open = `${name}: &str = r##"`;
  const start = src.indexOf(open) + open.length;
  const end = src.indexOf('"##;', start);
  return src.slice(start, end).split("\n").filter((l) => l.length > 0);
}

function fnv(s: string): string {
  let h = 0x811c9dc5;
  for (let i = 0; i < s.length; i++) {
    h ^= s.charCodeAt(i);
    h = Math.imul(h, 0x01000193) >>> 0;
  }
  return (h >>> 0).toString(16).padStart(8, "0");
}

const rows: string[] = [];
for (const line of block("REGISTRY_CASES")) {
  const p = policy.createBashPermissionRulePolicy(line);
  const rules = p.suggestedPermissionUpdates.flatMap((u: { rules: { ruleContent: string }[] }) => u.rules.map((r) => r.ruleContent));
  const id = perf.classifySafeCommandIdentity(line);
  const row = `${rules.join(",")}|${id.name}|${id.count ?? ""}`;
  rows.push(row);
  if (process.argv.includes("--rows")) console.log(`${JSON.stringify(line)}\t${row}`);
}
console.log(`rows ${rows.length} combined ${fnv(rows.join("\n"))}`);
