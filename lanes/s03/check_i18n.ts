// Checks the Rust catalogs of crates/zc-i18n against the original TypeScript catalogs.
// Run: ./x js lanes/s03/check_i18n.ts
//
// Part A: every plain text field (`key: "text"`) of the Rust source must equal, as a multiset
//   of (snake_case key, decoded text) pairs, the string leaves of the TypeScript catalog.
// Part B: calls every catalog function with fixed sample arguments, joins the results as
//   `label=JSON` lines, and prints the length and FNV-1a 64 hash of the dump. The unit test
//   `catalog_functions_match_the_original` of crates/zc-i18n/src/index.rs pins these numbers.
import { readFileSync } from "node:fs";

const I18N = "/path/to/polybius-dev/ZCodium/apps/zcode-cli/packages/i18n/src";
const RUST = "/path/to/polybius-dev/Rust-Port/crates/zc-i18n/src/locales";

const { enUS } = await import(`${I18N}/locales/en-US.ts`);
const { zhCN } = await import(`${I18N}/locales/zh-CN.ts`);
const { faIR } = await import(`${I18N}/locales/fa.ts`);

const catalogs: Array<[string, string, any]> = [
  ["en-US", "en_us.rs", enUS],
  ["zh-CN", "zh_cn.rs", zhCN],
  ["fa-IR", "fa.rs", faIR],
];

const snake = (key: string) => key.replace(/[A-Z]/g, (c) => `_${c.toLowerCase()}`);

function leaves(value: any, out: Array<[string, string]>, key = "") {
  if (typeof value === "string") {
    if (key !== "locale") out.push([snake(key), value]);
  } else if (typeof value === "function") {
    // checked by part B
  } else {
    for (const [k, v] of Object.entries(value)) leaves(v, out, k);
  }
}

function decodeRust(literal: string): string {
  return literal.replace(/\\(u\{([0-9a-fA-F]+)\}|n|"|\\|')/g, (_m, g1, hex) => {
    if (hex) return String.fromCodePoint(parseInt(hex, 16));
    return g1 === "n" ? "\n" : g1;
  });
}

let failures = 0;
for (const [tag, file, catalog] of catalogs) {
  const source = readFileSync(`${RUST}/${file}`, "utf8");
  const code = source
    .split("\n")
    .filter((line) => !line.trimStart().startsWith("//"))
    .join("\n");
  const rustPairs: Array<[string, string]> = [];
  const re = /\b([a-z_][a-z0-9_]*):\s*"((?:[^"\\]|\\.)*)"\s*[,}]/g;
  for (let m = re.exec(code); m; m = re.exec(code)) rustPairs.push([m[1], decodeRust(m[2])]);
  const tsPairs: Array<[string, string]> = [];
  leaves(catalog, tsPairs);
  const count = (pairs: Array<[string, string]>) => {
    const map = new Map<string, number>();
    for (const [k, v] of pairs) map.set(`${k}\u0000${v}`, (map.get(`${k}\u0000${v}`) ?? 0) + 1);
    return map;
  };
  const rustCount = count(rustPairs);
  const tsCount = count(tsPairs);
  let missing = 0;
  let extra = 0;
  for (const [k, n] of tsCount) {
    if ((rustCount.get(k) ?? 0) !== n) {
      missing += 1;
      console.log(`${tag}: TS leaf not matched in Rust: ${JSON.stringify(k.split("\u0000"))}`);
    }
  }
  for (const [k, n] of rustCount) {
    if ((tsCount.get(k) ?? 0) !== n) {
      extra += 1;
      console.log(`${tag}: Rust text not in TS: ${JSON.stringify(k.split("\u0000"))}`);
    }
  }
  console.log(`${tag}: TS leaves ${tsPairs.length}, Rust pairs ${rustPairs.length}, unmatched TS ${missing}, unmatched Rust ${extra}`);
  failures += missing + extra + (tsPairs.length === rustPairs.length ? 0 : 1);
}

function dump(copy: any): string {
  const lines: string[] = [];
  const add = (label: string, value: string) => lines.push(`${label}=${JSON.stringify(value)}`);
  const { cli, tui } = copy;
  add("cli.errors.localeUnsupported", cli.errors.localeUnsupported("fr-FR"));
  add("cli.help", cli.help("1.2.3"));
  for (const n of [0, 1, 7]) add(`input.queuedMore(${n})`, tui.input.queuedMore(n));
  add("input.queuedTitle(3)", tui.input.queuedTitle(3));
  add("input.restoredWithAttachments(2)", tui.input.restoredPreviousInputWithAttachments(2));
  add("model.requestFailed", tui.model.requestFailed("boom"));
  add("model.responseReceivedWithTokens", tui.model.responseReceivedWithTokens("1,234"));
  for (const [attempt, maxAttempts] of [[2, 5], [1, 1], [3, 0], [1, 2]]) {
    add(
      `model.retryScheduled(${attempt},${maxAttempts})`,
      tui.model.retryScheduled({ attempt, delay: "1.5s", maxAttempts, reason: "rate limit" }),
    );
  }
  const sb = tui.sidebar;
  add("subagents.ended(4)", sb.subagents.ended(4));
  add("api.more(5)", sb.api.more(5));
  add("cache.readWrite", sb.cache.readWrite({ read: "10", write: "20" }));
  add("modifiedFiles.more(6)", sb.modifiedFiles.more(6));
  add("mcp.more(7)", sb.mcp.more(7));
  add("mcp.summary", sb.mcp.summary({ connected: 2, total: 3 }));
  add("mcp.tools(1)", sb.mcp.tools(1));
  add("mcp.tools(2)", sb.mcp.tools(2));
  add("mcp.tools(0)", sb.mcp.tools(0));
  add("request.errorWithStatus(503)", sb.request.errorWithStatus(503));
  add("run.draftChars(9)", sb.run.draftChars(9));
  add("todos.more(8)", sb.todos.more(8));
  const st = tui.status;
  add("status.permissionRequested", st.permissionRequested("Bash"));
  add("status.permissionResolved", st.permissionResolved("Bash"));
  add("status.targetChanged", st.targetChanged("set"));
  add("status.toolCompleted", st.toolCompleted("Read"));
  add("status.toolFailed", st.toolFailed("Read"));
  add("status.toolPending", st.toolPending("Read"));
  add("status.toolRunning", st.toolRunning("Read"));
  const tr = tui.transcript;
  add("compact.retry", tr.compact.retry("/compact"));
  add("compact.retrying(1,3)", tr.compact.retrying({ attempt: 1, maxAttempts: 3 }));
  add("compact.retrying(1,0)", tr.compact.retrying({ attempt: 1, maxAttempts: 0 }));
  add("compact.retrying(2,-4)", tr.compact.retrying({ attempt: 2, maxAttempts: -4 }));
  const wf = tr.workflow;
  add("workflow.actorRow", wf.actorRow({ name: "a", status: "running" }));
  add("workflow.usage", wf.usage({ spentTokens: 1234 }));
  add(
    "workflow.collapsed",
    wf.collapsed({ label: "wf", status: "running", nodesSettled: 1, nodesTotal: 4 }),
  );
  add("workflow.error", wf.error("bad"));
  add("workflow.nodes", wf.nodes({ nodesSettled: 2, nodesTotal: 5 }));
  add("workflow.result", wf.result("ok"));
  add("workflow.interruptedNotice", wf.interruptedNotice({ label: "wf", runId: "run_1" }));
  const sel = tui.selection;
  add("selection.disabled", sel.disabled("why"));
  add("selection.filterLine(empty)", sel.filterLine({ filter: "" }));
  add("selection.filterLine(ab)", sel.filterLine({ filter: "ab" }));
  add("selection.filterLine(ab,h)", sel.filterLine({ filter: "ab", help: "h" }));
  add("selection.filterLine(empty,empty)", sel.filterLine({ filter: "", help: "" }));
  add("fileMention.row(true)", tui.fileMention.row({ path: "src/a.rs", selected: true }));
  add("fileMention.row(false)", tui.fileMention.row({ path: "src/a.rs", selected: false }));
  add("slash.row(true)", tui.slash.row({ name: "help", selected: true, summary: "s" }));
  add("slash.row(false)", tui.slash.row({ name: "help", selected: false, summary: "s" }));
  return lines.join("\n");
}

function fnv1a64(text: string): bigint {
  let hash = 0xcbf29ce484222325n;
  for (const byte of new TextEncoder().encode(text)) {
    hash ^= BigInt(byte);
    hash = (hash * 0x100000001b3n) & 0xffffffffffffffffn;
  }
  return hash;
}

for (const [tag, , catalog] of catalogs) {
  const text = dump(catalog);
  const bytes = new TextEncoder().encode(text).length;
  console.log(`${tag}: dump ${bytes} bytes, fnv1a64 0x${fnv1a64(text).toString(16).padStart(16, "0")}`);
}
if (process.argv.includes("--dump")) console.log(dump(faIR));
console.log(failures === 0 ? "PART A OK" : `PART A FAILED (${failures})`);
