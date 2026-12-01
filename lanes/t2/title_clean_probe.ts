// Lane t2, eighth brief: the generated title's cleanup (`cleanGeneratedTitle`) and the input
// normalisation (`normalizeTitleInput`, the 10 code point guard) of
// core/src/runtime/methods/title-generation-sidecar.ts and session-title.ts, run case by case.
// The private functions are cut out of the original's source text as they are and transpiled
// with Bun's transpiler, so the answers are the original code's. Non-ASCII is written with
// String.fromCodePoint and printed escaped. No HOME, no database, no network.
// Run: ./x js lanes/t2/title_clean_probe.ts
import { readFileSync } from "node:fs";
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const src = readFileSync(`${R}/core/src/runtime/methods/title-generation-sidecar.ts`, "utf8");
const cut = (from: string, to: string) => {
  const a = src.indexOf(from);
  const b = src.indexOf(to, a);
  if (a < 0 || b < 0) throw new Error(`cannot cut ${from}`);
  return src.slice(a, b);
};
const body = [
  cut("const MAX_TITLE_INPUT_CHARS", "// "),
  cut("export function normalizeTitleInput", "function positiveTimeoutMs").replace("export ", ""),
].join("\n");
const js = new Bun.Transpiler({ loader: "ts" }).transformSync(body);
const fns = new Function(`${js}\nreturn { cleanGeneratedTitle, normalizeTitleInput, MAX_TITLE_CHARS, MAX_TITLE_INPUT_CHARS };`)();
const sess = readFileSync(`${R}/core/src/runtime/methods/session-title.ts`, "utf8");
const minChars = /MIN_GENERATED_TITLE_INPUT_CHARS = (\d+)/.exec(sess)![1];

const esc = (v: unknown) =>
  JSON.stringify(v)?.replace(/[^\x20-\x7e]/g, (c) => `\\u{${c.codePointAt(0)!.toString(16)}}`) ?? "undefined";
const cp = (...xs: number[]) => String.fromCodePoint(...xs);
const long = "Refactor the session store so that every table is written in the original order and checked";
const cases: Array<[string, string]> = [
  ["json", '{"title":"Fix the parser"}'],
  ["think+json+dot", '<think>hmm\nmore</think>{"title":"Fix the parser."}'],
  ["THINK upper", "<THINK>x</THINK>Plain title"],
  ["fenced json", '```json\n{"title":"Fenced title"}\n```'],
  ["fenced bare", '```\n{"title":"No lang fence"}\n```'],
  ["fenced crlf", '```json\r\n{"title":"Crlf fence"}\r\n```'],
  ["heading lines", "# Heading title\nsecond line"],
  ["quoted bang", '"Quoted title!"'],
  ["blank lines", "  \n\n  First line  \nSecond"],
  ["dots only", "..."],
  ["question only", "???"],
  ["empty", ""],
  ["space only", "   "],
  ["title number", '{"title": 42}'],
  ["no title key", '{"name":"x"}'],
  ["empty title", '{"title":""}'],
  ["inner spaces", "Fix   the\tparser"],
  ["smart quotes", `${cp(0x201c)}Smart title${cp(0x201d)}`],
  ["single smart", `${cp(0x2018)}Single${cp(0x2019)}`],
  ["fullwidth colon", `Title here${cp(0xff1a)}`],
  ["cjk period", `${cp(0x4fee, 0x590d)}${cp(0x3002)}`],
  ["korean only", cp(0xd55c, 0xad6d, 0xc5b4)],
  ["katakana mark", cp(0x30fc)],
  ["long 120", `${long} today`],
  ["exactly 100", "a".repeat(100)],
  ["101", "b".repeat(101)],
  ["long ends space", `${"word ".repeat(19)}tail end of it`],
  ["nbsp inside", `Nbsp${cp(0xa0)}${cp(0xa0)}title`],
  ["backticks", "`code title`"],
  ["hash no space", "#Tag title"],
  ["mixed punct", "Title,;:.!?"],
  ["json with spaces", '  {"title":"  Padded  "}  '],
  ["array", '["title"]'],
  ["think only", "<think>only thoughts</think>"],
  ["unclosed think", "<think>open\nVisible line"],
];
for (const [name, raw] of cases) console.log(`clean\t${name}\t${esc(raw)}\t=>\t${esc(fns.cleanGeneratedTitle(raw))}`);

const inputs: Array<[string, string]> = [
  ["trim collapse", "  a\n\tb  c  "],
  ["nbsp", `x${cp(0xa0)}y`],
  ["line sep", `x${cp(0x2028)}y`],
  ["long 1300", "z".repeat(1300)],
  ["empty", "   "],
];
for (const [name, raw] of inputs) {
  const n = fns.normalizeTitleInput(raw);
  console.log(`normalize\t${name}\t=>\tlen=${n.length}\t${esc(n.length > 40 ? `${n.slice(0, 12)}...` : n)}`);
}
const guard = (s: string) => Array.from(fns.normalizeTitleInput(s)).length >= Number(minChars);
for (const s of ["123456789", "1234567890", " 12345 6789 ", "abcdefghi" + cp(0x10348)]) {
  console.log(`guard\t${esc(s)}\t=>\t${guard(s)}\tutf16=${fns.normalizeTitleInput(s).length}`);
}
console.log(`consts\tMAX_TITLE_CHARS=${fns.MAX_TITLE_CHARS}\tMAX_TITLE_INPUT_CHARS=${fns.MAX_TITLE_INPUT_CHARS}\tMIN=${minChars}`);
