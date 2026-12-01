// Generator of the Rust tables of the read-only Bash policy, from the original's runtime values
// (so no table is transcribed by hand). Prints, per TypeScript file, the Rust items that hold its
// tables. Flag tables: one `FlagSet` with the flag names grouped by kind (space separated).
// Policies: `P { .. }` with the callback named in snake_case, the regex source, and the flag set
// (a named table where the original uses the same object, else the resolved inline set).
// Run: ./x js lanes/t2/readonly_tables_gen.ts [--exports]
const H = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/src/tool/handlers";
const files = ["flags-file", "flags-git", "flags-process", "flags-text"];
const flagModules: Record<string, Record<string, unknown>> = {};
for (const f of files) flagModules[f] = await import(`${H}/bash-readonly-policy-${f}.ts`);
const simple = await import(`${H}/bash-readonly-policy-simple-commands.ts`);
const gitCore = await import(`${H}/bash-readonly-policy-git-subcommands-core.ts`);
const gitHistory = await import(`${H}/bash-readonly-policy-git-subcommands-history.ts`);
const mwCore = await import(`${H}/bash-readonly-policy-multiword-core.ts`);
const mwGh = await import(`${H}/bash-readonly-policy-multiword-gh.ts`);

const KINDS: Record<string, string> = {
  none: "none",
  string: "string",
  number: "number",
  optionalString: "optional_string",
  char: "char_",
  "{}": "braces",
  EOF: "eof",
};

const named = new Map<unknown, string>();
for (const f of files) for (const [k, v] of Object.entries(flagModules[f])) if (v && typeof v === "object" && !(v instanceof RegExp)) named.set(v, k);

function flagSet(table: Record<string, string>): string {
  const groups: Record<string, string[]> = {};
  for (const [flag, kind] of Object.entries(table)) (groups[KINDS[kind]] ??= []).push(flag);
  const fields = Object.entries(groups).map(([kind, flags]) => `${kind}: "${flags.join(" ")}"`);
  return `FlagSet { ${fields.join(", ")}, ..FlagSet::EMPTY }`;
}

const snake = (s: string) => s.replace(/[A-Z]/g, (c) => "_" + c.toLowerCase());

function policy(p: Record<string, unknown>): string {
  const parts: string[] = [];
  if (p.allowAnyArgs) parts.push("allow_any_args: true");
  if (p.allowCompactNumericCountFlag) parts.push("allow_compact_numeric_count_flag: true");
  if (p.commandOnly) parts.push("command_only: true");
  if (p.regex) parts.push(`regex: Some(${JSON.stringify((p.regex as RegExp).source)})`);
  if (p.respectsDoubleDash !== undefined) parts.push(`respects_double_dash: Some(${p.respectsDoubleDash})`);
  if (p.additionalCommandIsDangerousCallback) parts.push(`additional_command_is_dangerous_callback: Some(${snake((p.additionalCommandIsDangerousCallback as { name: string }).name)})`);
  if (p.safeFlags) {
    const name = named.get(p.safeFlags);
    parts.push(`safe_flags: Some(${name ? `&${name}` : `&${flagSet(p.safeFlags as Record<string, string>)}`})`);
  }
  for (const k of Object.keys(p)) if (!["allowAnyArgs", "allowCompactNumericCountFlag", "commandOnly", "regex", "respectsDoubleDash", "additionalCommandIsDangerousCallback", "safeFlags"].includes(k)) parts.push(`/* UNKNOWN ${k} */`);
  return `P { ${parts.join(", ")}, ..P::EMPTY }`;
}

function entries(list: Iterable<[string, Record<string, unknown>]>, name: string): string {
  const rows = [...list].map(([k, p]) => `    (${JSON.stringify(k)}, ${policy(p)}),`);
  return `pub(crate) const ${name}: &[(&str, P)] = &[\n${rows.join("\n")}\n];`;
}

if (process.argv.includes("--exports")) {
  for (const f of files) for (const [k, v] of Object.entries(flagModules[f])) console.log(f, k, v instanceof RegExp ? `RegExp ${v.source} ${v.flags}` : typeof v);
  for (const [k, v] of Object.entries(simple)) console.log("simple", k, v instanceof Map ? `Map(${v.size})` : v instanceof Set ? `Set(${v.size})` : typeof v);
} else {
  for (const f of files) {
    console.log(`// ==== ${f}`);
    for (const [k, v] of Object.entries(flagModules[f])) {
      if (v instanceof RegExp) console.log(`pub const ${k}: &str = ${JSON.stringify(v.source)}; // flags "${v.flags}"`);
      else if (v && typeof v === "object") console.log(`pub const ${k}: FlagSet = ${flagSet(v as Record<string, string>)};`);
      else console.log(`// OTHER ${k} ${typeof v}`);
    }
  }
  console.log("// ==== simple-commands");
  console.log(entries(simple.READONLY_COMMAND_POLICIES, "READONLY_COMMAND_POLICIES"));
  console.log(`// GIT_GLOBAL_NO_VALUE_FLAGS ${JSON.stringify([...simple.GIT_GLOBAL_NO_VALUE_FLAGS])}`);
  console.log(`// GIT_GLOBAL_VALUE_FLAGS ${JSON.stringify([...simple.GIT_GLOBAL_VALUE_FLAGS])}`);
  console.log(`// GIT_GLOBAL_DANGEROUS_FLAGS ${JSON.stringify([...simple.GIT_GLOBAL_DANGEROUS_FLAGS])}`);
  console.log(`// READONLY_ALLOW_ANY_ARG_COMMANDS ${[...simple.READONLY_ALLOW_ANY_ARG_COMMANDS].join(" ")}`);
  console.log("// ==== git-subcommands-core");
  console.log(entries(gitCore.GIT_READONLY_SUBCOMMAND_POLICY_ENTRIES_CORE, "GIT_READONLY_SUBCOMMAND_POLICY_ENTRIES_CORE"));
  console.log("// ==== git-subcommands-history");
  console.log(entries(gitHistory.GIT_READONLY_SUBCOMMAND_POLICY_ENTRIES_HISTORY, "GIT_READONLY_SUBCOMMAND_POLICY_ENTRIES_HISTORY"));
  console.log("// ==== multiword-core");
  console.log(entries(mwCore.READONLY_MULTIWORD_POLICY_ENTRIES_CORE, "READONLY_MULTIWORD_POLICY_ENTRIES_CORE"));
  console.log("// ==== multiword-gh");
  console.log(entries(mwGh.READONLY_MULTIWORD_POLICY_ENTRIES_GH, "READONLY_MULTIWORD_POLICY_ENTRIES_GH"));
}
