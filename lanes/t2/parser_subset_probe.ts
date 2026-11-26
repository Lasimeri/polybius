// Differential table for the simple-command subset of the Bash analysis: the original's
// analyzeBashCommand (unbash 4.0.1) for several hundred generated inputs. Each row prints the
// input, the first 8 hex digits of SHA-256 over JSON.stringify(analysis), and a short summary.
// The generator below is mirrored exactly in the Rust test (bash_command_parser.rs).
// Run: ./x js lanes/t2/parser_subset_probe.ts [--rows]
import { createHash } from "node:crypto";
const H = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/src/tool/handlers";
const { analyzeBashCommand } = await import(`${H}/bash-command-parser.ts`);

const cp = String.fromCodePoint;
const E = cp(0xe9);
const NIHON = cp(0x65e5) + cp(0x672c);
const SMILE = cp(0x1f600);

export const FIRST = [
  "ls", "git", "tcc", "cat", "echo", "rm", "mkdir", "grep", "rg", "sed", "find", "diff", "test", "[", "make", "cd", "pwd",
  "true", ":", "if", "then", "else", "elif", "fi", "case", "esac", "for", "select", "while", "until", "do", "done", "in",
  "function", "time", "coproc", "[[", "]]", "!", "{", "}", "declare", "export", "local", "readonly", "typeset", "alias",
  "eval", "exec", "command", "builtin", "let", "a=b", "1a=b", "=a", "x=", "./run.sh", "/usr/bin/env", "-x", "caf" + E,
  NIHON, SMILE, "a.b", "x+y", "%a", "@a", "^a", ",a", "a]", "a:b", "--",
];
export const ARGS = [
  "-la", "/some/dir", "status", "-run", "x.c", "a.b", "foo_bar", "a-b", "./x", "../y", "a=b", "=a", "%x", "@x", "+x",
  "^x", ",x", ":x", "x:y", "a]b", "]", "caf" + E, NIHON, SMILE, "'q'", "\"q\"", "\\x", "$x", "`x`", "a;b", "a&b",
  "a|b", "(x)", "{x}", "a<b", "a>b", "*.c", "a?", "[ab]", "~", "~/x", "#c", "a#b", "!x", "a!b", "a{b", "a}b", "x\ny",
  "--", "-", "--flag=v", "0", "-1", "2>x", "a\\", "if", "then", "in", "time", "!",
];
const PAIR = ["-la", "/some/dir", "x.c", "a=b", ":x", "caf" + E, "--", "-", "0", "if"];
const SPACES = [" ", "  ", "\t", " \t ", "\r", "\v", "\f", cp(0xa0), "\n", " \n"];
const EDGES = [
  "  ls -la  ", "\tls\t", "ls -la\n", "\nls", "ls\n\n", " ls", "ls ", "ls\t-la\t/x", "ls  -la   /x", "ls -la #c",
  "ls -la;", "ls -la &", "ls -la && pwd", "ls | wc", "ls > x", "(ls)", "{ ls; }", "ls `pwd`", "ls $(pwd)", "ls \"a b\"",
  "ls 'a b'", "ls a\\ b", "x=1 ls", "time ls -la", "! ls", "ls -- -x", "git status --short", "tcc -run x.c",
  "git -C /r log --oneline -5", "find . -name x", "sed -i s/a/b/ f", "grep -rn foo src", "rm -rf build", "",
  ". x", ".. y", "- x", "% x", "^ x", "+ x", "@ x", ", x", "_ x", "__x y", "x_ y", "A=b c", "a+=b c", "ab=1",
  "ls " + cp(0x3bb), cp(0x416) + " x", "ls e" + cp(0x301), "ls " + cp(0x2028) + "x", "ls x" + cp(0xfeff),
  "make -j8 all", "cargo test --workspace", "npm run build:prod", "tar -xzf a.tar.gz -C dir", "chmod 0755 f",
  "git commit -m wip", "rm -rf /", "rm -fr x", "rm -r -f x", "ssh user@host", "curl https://x.y/z?a=b",
];

export function inputs(): string[] {
  const rows: string[] = [];
  for (const f of FIRST) rows.push(f);
  for (const f of FIRST) rows.push(`${f} -la`);
  for (const a of ARGS) rows.push(`ls ${a}`);
  for (const a of ARGS) rows.push(`${a} ls`);
  for (const a of PAIR) for (const b of PAIR) rows.push(`echo ${a} ${b}`);
  for (const s of SPACES) rows.push(`ls${s}-la`);
  for (const s of SPACES) rows.push(`${s}ls${s}`);
  rows.push(...EDGES);
  return rows;
}

const digest = (value: unknown) => createHash("sha256").update(JSON.stringify(value)).digest("hex").slice(0, 8);
const rows = inputs();
const digests: string[] = [];
let simple = 0;
for (const input of rows) {
  const analysis = analyzeBashCommand(input);
  const d = digest(analysis);
  digests.push(d);
  const one = analysis.commands.length === 1 && !analysis.hasParseErrors && !analysis.hasUnsupportedSyntax && !analysis.hasDynamicWords && !analysis.hasRedirects;
  if (one) simple += 1;
  if (process.argv.includes("--rows")) {
    const c = analysis.commands;
    const summary = analysis.hasParseErrors ? "PARSE_ERROR" : `${c.length} cmd ${JSON.stringify(c.map((x: { argv: string[]; name: string; words: { start: number; end: number }[]; commandText: string; hasAssignmentPrefix: boolean; hasDynamicWords: boolean; operatorBefore?: string }) => [x.name, x.argv, x.words.map((w) => [w.start, w.end]), x.commandText, x.hasAssignmentPrefix ? "ASSIGN" : "", x.hasDynamicWords ? "DYN" : "", x.operatorBefore ?? ""]))} unsup=${JSON.stringify(analysis.unsupportedNodeTypes)} dyn=${analysis.hasDynamicWords} redir=${analysis.hasRedirects}`;
    console.log(`${JSON.stringify(input)}\t${d}\t${summary}`);
  }
}
console.log(`rows ${rows.length} single-plain ${simple}`);
console.log(`DIGESTS ${digests.join("")}`);
