// Rows of the original for session/claude-native/claudeNativeSessionHeadParser.ts, called directly.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/claude_session_head_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/claude_session_head_probe.mjs record
//
// EVERY HEAD IS INVENTED: no session of any program is read, and no path in a row is opened.
// A row holds `entries`, the records handed in, and `answer`: of hasClaudeNativeSidechainMarker for
// the kind `sidechain`, of extractClaudeNativeSessionHeadInfo for every other kind. A member that an
// answer does not hold was undefined or absent. In the rows of the kinds `time` and `difference` a
// value that is no time lets the next place answer, which holds FALLBACK where the row has one.
// A row of the kind `difference` holds a value for which the port's side is another one: a number
// outside the range of i64, or a date text that zc_json::date refuses.
// The zone is a fixture, set below; `meta` holds its offsets for the dates without a zone (2026).
process.env.TZ = "Europe/Berlin";
const { existsSync, writeFileSync } = await import("node:fs");
const { fileURLToPath } = await import("node:url");
await import("../t23/node_ts_hooks.mjs");
const SERVICES = "/path/to/polybius-dev/ref/ZCodium-build/packages/services/src";
const original = await import(`${SERVICES}/session/claude-native/claudeNativeSessionHeadParser.ts`);

const CWD = "/srv/work/app";
const FALLBACK = 1700000000001;
const cases = [];
const add = (kind, name, ...entries) => cases.push({ kind, name, entries });

const user = (content, more = {}) => ({ type: "user", cwd: CWD, message: { role: "user", content }, ...more });
const assistant = (content, more = {}, message = {}) => ({
  type: "assistant", cwd: CWD, message: { role: "assistant", content, ...message }, ...more });

const sidechain = () => {
  add("sidechain", "no-record");
  add("sidechain", "no-marker", user("hi"));
  add("sidechain", "on-the-record", { isSidechain: true });
  add("sidechain", "on-the-message", { message: { isSidechain: true } });
  add("sidechain", "on-the-request", { request: { isSidechain: true } });
  add("sidechain", "false", { isSidechain: false });
  add("sidechain", "a-text", { isSidechain: "true" });
  add("sidechain", "a-number", { isSidechain: 1 });
  add("sidechain", "message-is-a-list", { message: [{ isSidechain: true }] });
  add("sidechain", "message-is-null", { message: null, request: { isSidechain: true } });
  add("sidechain", "second-record", user("hi"), { isSidechain: true });
};

const text = () => {
  const one = (name, content, more) => add("text", name, user(content, more));
  one("a-text", "Fix the build");
  one("empty", "");
  one("blanks", " \t\n ");
  one("list-of-texts", ["one", "two"]);
  one("list-with-blanks", ["one", "  ", "", "two "]);
  one("text-item", [{ type: "text", text: " one " }]);
  one("content-in-the-place-of-text", [{ type: "text", content: "one" }]);
  one("blank-text-then-content", [{ type: "text", text: "  ", content: "one" }]);
  one("text-is-a-number", [{ type: "text", text: 5, content: "one" }]);
  one("tool-result", [{ type: "tool_result", text: "one", content: "two" }]);
  one("tool-result-then-text", [{ type: "tool_result", content: "one" }, { type: "text", text: "two" }]);
  one("image-item", [{ type: "image", source: { data: "x" } }]);
  one("other-type-with-text", [{ type: "image", text: "one" }]);
  one("item-without-a-type", [{ text: "one" }]);
  one("odd-items", [null, 5, true, ["one"], { type: "text" }]);
  one("empty-list", []);
  one("an-object", { type: "text", text: "one" });
  one("a-number", 5);
  one("null-then-prompt", null, { request: { prompt: "from the prompt" } });
  one("empty-does-not-ask-the-prompt", "", { request: { prompt: "from the prompt" } });
  add("text", "no-message", { type: "user", cwd: CWD, request: { prompt: ["one", { text: "two" }] } });
  add("text", "message-is-a-text", { type: "user", message: "one", request: { prompt: "two" } });
  add("text", "message-is-a-list", { type: "user", message: [{ content: "one" }] });
  add("text", "no-message-no-request", { type: "user", cwd: CWD });
  one("meta", "one", { isMeta: true });
  one("meta-is-a-text", "one", { isMeta: "true" });
  add("text", "meta-on-the-message", { type: "user", cwd: CWD, message: { isMeta: true, content: "one" } });
  one("another-type", "one", { type: "system" });
  add("text", "no-type", { cwd: CWD, message: { content: "one" } });
  one("opened-file", "<ide_opened_file>a.txt</ide_opened_file>one");
  one("opened-file-alone", "<ide_opened_file>a.txt</ide_opened_file>");
  one("opened-file-not-closed", "<ide_opened_file>a.txt one");
  one("opened-file-in-capitals", "<IDE_Opened_File>a.txt</ide_opened_FILE>one");
  one("opened-file-across-lines", "one<ide_opened_file>a\nb\r\nc</ide_opened_file>two");
  one("opened-file-twice", "a<ide_opened_file>1</ide_opened_file>b<ide_opened_file>2</ide_opened_file>c");
  one("opened-file-nested", "<ide_opened_file>1<ide_opened_file>2</ide_opened_file>3</ide_opened_file>4");
  one("opened-file-not-closed-then-closed", "<ide_opened_file>1 <ide_opened_file>2</ide_opened_file>3");
  one("command-name", "<command-name>/x</command-name>one");
  one("command-of-another-closing-name", "<command-name>/x</command-args>one");
  one("local-command", "<local-command-stdout>out</local-command-stdout>one");
  one("local-closed-by-command", "<local-command-stdout>out</command-x>one");
  one("command-in-capitals", "<COMMAND-Name>/x</Command-NAME>one");
  one("command-not-closed", "<command-name>/x one");
  one("command-without-a-name", "<command->/x</command->one");
  one("command-with-an-attribute", "<command-name a=\"b\">/x</command-name>one");
  one("command-name-across-lines", "<command-a\nb>/x</command-c\nd>one");
  one("commands-alone", "<command-name>/x</command-name>\n<command-args></command-args>");
  one("command-around-a-file", "<command-name><ide_opened_file>1</command-name>2</ide_opened_file>3</command-x>4");
  one("another-tag-stays", "<b>one</b>");
  one("lines", "one\r\ntwo\rthree\nfour");
  one("odd-blanks-at-the-ends", "\ufeff\u00a0\u2003\u0085one\u0085\u3000\u2028");
  one("fifty-units", "x".repeat(50));
  one("fifty-one-units", "x".repeat(51));
  one("a-pair-that-ends-at-fifty", `${"x".repeat(48)}\ud834\udd1ey`);
};

const PLACES = [["timestamp"], ["createdAt"], ["updatedAt"], ["created_at"], ["updated_at"], ["time"],
  ["message", "timestamp"], ["message", "createdAt"], ["message", "updatedAt"], ["request", "timestamp"]];
const placed = (values) => {
  const entry = user("one");
  for (const [place, value] of values) {
    const [first, second] = PLACES[place];
    if (second === undefined) entry[first] = value;
    else entry[first] = { ...entry[first], [second]: value };
  }
  return entry;
};
const LIMITS = [0, -1, -1767000000000, 999999999, 1000000000, 1000000001, 1000000000.5, 1767000000.1239,
  999999999999, 1000000000000, 1000000000001, 1000000000000.5, 1767000000000.7, 9223372036854774784];
const BEYOND = [9223372036854775808, 1e19, 1e300, Number.MAX_VALUE];
const TEXTS = ["", " ", " 1767000000000\n", "+1767000000000", "0x19b6a1c2c00", "1_767_000_000_000", "1767000000000n",
  "1.767e12", "Infinity", "NaN", "later", "2026"];
const DATES = ["2026-01-02T03:04:05.678Z", "2026-07-02T03:04:05Z", "2026-07-02T03:04:05+05:30", "2026-07-02", "2026-01-02T03:04:05",
  "2026-07-02T03:04", "2026-07-02 03:04:05", "Jul 2, 2026", "2 Jul 2026 03:04:05", "Thu, 02 Jul 2026 03:04:05 GMT", "2 Jul 2026 03:04:05 +0200",
  "2026/07/02", "7/2/2026", "2026-13-02T03:04:05Z", "2026-02-30T03:04:05Z"];
const SLASHED = ["7/2/2026 10:00", "1/2/2026 10:00", "2026/07/02 10:00", "2026/01/02 10:00"];

const time = () => {
  PLACES.forEach((place, at) => add("time", `alone:${place.join(".")}`, placed([[at, 1767000000000 + at]])));
  for (let at = 0; at + 1 < PLACES.length; at += 1) {
    const name = PLACES[at].join(".");
    add("time", `before-the-next:${name}`, placed([[at, 1767000000000 + at], [at + 1, FALLBACK]]));
    add("time", `no-time-asks-the-next:${name}`, placed([[at, "later"], [at + 1, FALLBACK]]));
  }
  const values = (kind, group, list) =>
    list.forEach((value) => add(kind, `${group}:${JSON.stringify(value)}`, placed([[0, value], [1, FALLBACK]])));
  values("time", "number", LIMITS);
  values("time", "number-as-text", LIMITS.map(String));
  values("time", "text", TEXTS);
  values("time", "date", DATES);
  values("time", "other", [null, true, {}, [], [1767000000000], { timestamp: 1767000000000 }]);
  values("difference", "number", BEYOND);
  values("difference", "number-as-text", BEYOND.map(String));
  values("difference", "date", SLASHED);
};

const path = () => {
  const bare = { cwd: undefined };
  const last = user("one", bare);
  const seen = (name, ...entries) => add("path", name, ...entries, last);
  add("path", "on-the-record", user("one"));
  add("path", "on-the-message", { type: "user", message: { cwd: "/srv/b", content: "one" } });
  add("path", "on-the-request", { type: "user", request: { cwd: "/srv/c", prompt: "one" } });
  add("path", "the-record-wins", { type: "user", cwd: "/srv/a", message: { cwd: "/srv/b", content: "one" }, request: { cwd: "/srv/c" } });
  add("path", "a-blank-asks-the-next", { type: "user", cwd: "  ", message: { cwd: "", content: "one" }, request: { cwd: "/srv/c" } });
  add("path", "a-number-asks-the-next", { type: "user", cwd: 5, message: { cwd: "/srv/b", content: "one" } });
  add("path", "blanks-at-the-ends", user("one", { cwd: " /srv/a b/ " }));
  add("path", "none", last);
  seen("assistant-text", assistant("yes"));
  seen("assistant-list", assistant([{ type: "text", text: "yes" }]));
  seen("assistant-text-in-content", assistant([{ type: "text", content: "yes" }]));
  seen("assistant-list-of-texts", assistant(["yes"]));
  seen("assistant-blank", assistant("  "));
  seen("assistant-tags-alone", assistant("<command-name>/x</command-name>"));
  seen("assistant-tool-use", assistant([{ type: "tool_use", text: "yes" }]));
  seen("assistant-item-without-a-type", assistant([{ text: "yes" }]));
  seen("assistant-prompt-is-not-asked", assistant(undefined, { request: { prompt: "yes" } }));
  seen("assistant-error-on-the-record", assistant("yes", { isApiErrorMessage: true }));
  seen("assistant-error-on-the-message", assistant("yes", {}, { isApiErrorMessage: true }));
  seen("assistant-error-is-a-text", assistant("yes", { isApiErrorMessage: "true" }));
  seen("assistant-synthetic-on-the-record", assistant("yes", { model: " <synthetic> " }));
  seen("assistant-synthetic-on-the-message", assistant("yes", {}, { model: "<synthetic>" }));
  seen("assistant-model-on-the-record-wins", assistant("yes", { model: "m" }, { model: "<synthetic>" }));
  seen("assistant-meta", assistant("yes", { isMeta: true }));
  seen("first-assistant-without-a-path", assistant("yes", bare), assistant("yes", { cwd: "/srv/second" }), assistant("yes", { cwd: "/srv/third" }));
  add("path", "assistant-before-user", assistant("yes", { cwd: "/srv/first" }), user("one"));
  add("path", "a-meta-user-does-not-count", user("one", { isMeta: true, cwd: "/srv/first" }), last);
};

const head = () => {
  add("head", "no-record");
  add("head", "no-text", { type: "summary", summary: "one", cwd: CWD }, { type: "system" });
  add("head", "assistant-alone", assistant("yes", { timestamp: FALLBACK }));
  add("head", "tool-result-then-user", user([{ type: "tool_result", content: "x" }], { cwd: "/srv/first", timestamp: 1767000000000 }), user("two", { timestamp: FALLBACK }));
  add("head", "the-first-user-ends-it", user("one", { cwd: undefined }), user("two", { timestamp: FALLBACK }));
  add("head", "a-side-chain-counts", user("one", { isSidechain: true, timestamp: FALLBACK }));
  add("head", "whole", { type: "summary" }, assistant("yes", { cwd: "/srv/first" }), user("<command-name>/x</command-name>"), user("two", { timestamp: "2026-01-02T03:04:05.678Z" }));
};

const rowOf = ({ kind, name, entries }) => {
  const input = JSON.parse(JSON.stringify(entries));
  const answer = kind === "sidechain" ? original.hasClaudeNativeSidechainMarker(input) : original.extractClaudeNativeSessionHeadInfo(input);
  if (JSON.stringify(input) !== JSON.stringify(entries)) throw new Error(`the probe: ${name} was changed`);
  return { kind, name, entries: input, answer };
};
const offset = (at) => -new Date(at).getTimezoneOffset() * 60000;
const SUMMER = { from: Date.UTC(2026, 2, 29, 1), until: Date.UTC(2026, 9, 25, 1) };
const zone = {
  name: "Europe/Berlin", summer_from: SUMMER.from, summer_until: SUMMER.until,
  winter_offset_ms: offset(SUMMER.from - 1), summer_offset_ms: offset(SUMMER.from),
};
if (offset(SUMMER.until - 1) !== zone.summer_offset_ms || offset(SUMMER.until) !== zone.winter_offset_ms || zone.summer_offset_ms !== 7200000 || zone.winter_offset_ms !== 3600000)
  throw new Error("the probe: the fixture zone has not taken hold");

const mode = process.argv[2];
if (mode === "small") {
  add("sidechain", "small", { isSidechain: true });
  add("text", "small", user("<command-name>/x</command-name>one"));
  add("time", "small", placed([[0, "2026-07-02T03:04"]]));
  add("time", "small", placed([[0, 1767000000000.7], [1, FALLBACK]]));
  add("difference", "small", placed([[0, 1e300], [1, FALLBACK]]));
  add("path", "small", assistant("yes", { cwd: "/srv/first" }), user("one"));
  add("head", "small");
  for (const row of cases.map(rowOf)) console.log(row.kind, Object.keys(row).join(","), JSON.stringify(row.answer));
} else if (mode === "record") {
  for (const fill of [sidechain, text, time, path, head]) fill();
  const counts = {};
  for (const { kind } of cases) counts[kind] = (counts[kind] ?? 0) + 1;
  const rows = [{ kind: "meta", node: process.version, zone, fallback: FALLBACK, counts }, ...cases.map(rowOf)];
  const out = fileURLToPath(new URL("./claude_session_head_probe.out", import.meta.url));
  const escaped = (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`;
  const written = rows.map((row) => `${JSON.stringify(row).replace(/[^ -~]/g, escaped)}\n`).join("");
  const names = new Set(cases.map(({ kind, name }) => `${kind} ${name}`));
  if (existsSync(out) || /[^\n -~]/.test(written) || names.size !== cases.length || /home|NVMe/i.test(written)) {
    console.log("REFUSED: the record stands, a character outside ASCII, a name twice, or a place of the machine");
    process.exit(1);
  }
  writeFileSync(out, written);
  console.log("rows", rows.length, "counts", JSON.stringify(counts), "bytes", written.length);
}
