// Rows of the original for zcode-agent/zcodeAgentBrowserAmbientContext.ts.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/browser_ambient_context_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/browser_ambient_context_probe.mjs record
//
// The executor is a double that records what it is asked and answers what the row holds: `list`,
// `controlled` (the answer to the command `list`) and `users` (the answer to `listUserTabs`); the
// text "fails" stands for an error. No browser is asked. A random id is written as its form, and
// `ids` counts how many different ones there were. A long address is written as a head, a letter
// and the number of its repeats.
import { existsSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

await import("../t23/node_ts_hooks.mjs");
const out = fileURLToPath(new URL("./browser_ambient_context_probe.out", import.meta.url));
const taken = existsSync(out);
const { collectBrowserAmbientContext } = await import("/path/to/polybius-dev/ref/ZCodium-build/packages/services/src/zcode-agent/zcodeAgentBrowserAmbientContext.ts");
const rows = [{ kind: "meta", node: process.version }];
const uuid = /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/;

const target = { sessionId: "s1", workspacePath: "/work/a" };
const backend = (type, id = `${type}-1`, generation = 3) => ({ id, generation, type, name: "browser", capabilities: {} });
const viewport = { width: 800, height: 600 };
const tab = (tabId, url, more = {}) => ({ tabId, url, title: "t", viewport, ...more });
const tabs = (...list) => ({ ok: true, tabs: list, elapsedMs: 1 });
const users = (...list) => ({ ok: true, userTabs: list, elapsedMs: 1 });
const iab = [backend("iab")];
const long = (value) => (typeof value === "string" && value.length > 200 ? { head: value.slice(0, -value.match(/a*$/)[0].length), repeats: value.match(/a*$/)[0].length } : value);
const shorten = (value) => JSON.parse(JSON.stringify(value), (_, inner) => long(inner));

const row = async (name, { list, controlled, users: userAnswer, ...input }, about = target) => {
  const calls = [];
  const ids = new Set();
  const take = (what, { requestId, ...rest }) => {
    ids.add(requestId);
    calls.push({ what, requestId: uuid.test(requestId) ? "UUID" : "other", ...rest });
  };
  const answer = async (value) => {
    if (value === "fails") throw new Error("refused");
    return value;
  };
  const executor = {
    list: (asked) => (take("list", asked), answer(list)),
    execute: (asked) => (take("execute", asked), answer(asked.command.method === "list" ? controlled : userAnswer)),
  };
  const context = await collectBrowserAmbientContext(input.absent ? undefined : executor, about);
  rows.push(shorten({ kind: "collect", name, absent: input.absent === true, target: about, list, controlled, users: userAnswer, calls, ids: ids.size, context: context ?? null }));
};
const one = { list: iab, controlled: tabs(tab("a", "https://one.test/")), users: users() };

await row("no-executor", { ...one, absent: true });
await row("one-tab", one);
await row("every-member", one, { sessionId: "s", workspacePath: "/w", workspaceIdentity: " id ", remoteSessionId: "r", clientMode: "web-remote-replayable" });
await row("a-blank-identity", one, { ...target, workspaceIdentity: " \t\u00a0\ufeff" });
await row("an-empty-identity", one, { ...target, workspaceIdentity: "", remoteSessionId: "" });
await row("an-identity-with-a-next-line-character", one, { ...target, workspaceIdentity: "\u0085" });
await row("the-list-fails", { ...one, list: "fails" });
await row("no-browser", { ...one, list: [] });
await row("another-browser", { ...one, list: [backend("extension"), backend("cdp")] });
await row("the-first-of-two", { ...one, list: [backend("extension"), backend("iab", "first", 0), backend("iab", "second", 9)] });
await row("controlled-fails", { ...one, controlled: "fails", users: users({ id: "u", url: "https://user.test/" }) });
await row("users-fail", { ...one, users: "fails" });
await row("both-fail", { ...one, controlled: "fails", users: "fails" });
await row("controlled-not-ok", { ...one, controlled: { ...tabs(tab("a", "https://one.test/")), ok: false }, users: users({ id: "u" }) });
await row("controlled-refused-by-the-schema", { ...one, controlled: { ...tabs(tab("a", "https://one.test/")), more: 1 }, users: users({ id: "u" }) });
await row("one-bad-tab-refuses-all", { ...one, controlled: tabs(tab("a", "https://one.test/"), { tabId: "b" }) });
await row("users-refused-by-the-schema", { ...one, users: users({ id: "" }) });
await row("no-tabs-at-all", { ...one, controlled: tabs(), users: users() });
await row("no-lists", { ...one, controlled: { ok: true, elapsedMs: 1 }, users: { ok: true, elapsedMs: 1 } });
await row("no-answers", { ...one, controlled: null, users: null });
await row("a-tab-in-both-lists", { ...one, users: users({ id: "a", url: "https://user.test/" }, { id: "b" }) });
await row("a-tab-twice", { ...one, controlled: tabs(tab("a", "https://one.test/"), tab("a", "https://two.test/")) });
await row("the-active-one-wins", { ...one, controlled: tabs(tab("a", "https://one.test/"), tab("b", "https://two.test/", { active: true }), tab("c", "https://three.test/", { active: true })), users: users({ id: "u", url: "https://user.test/" }) });
await row("a-user-tab-before-an-inactive-one", { ...one, controlled: tabs(tab("a", "https://one.test/", { active: false })), users: users({ id: "u", url: "https://user.test/" }, { id: "v", url: "https://other.test/" }) });
await row("a-first-user-tab-without-an-address", { ...one, controlled: tabs(tab("a", "https://one.test/"), tab("b", "https://two.test/")), users: users({ id: "u" }, { id: "v", url: "https://other.test/" }) });
await row("the-last-of-the-inactive", { ...one, controlled: tabs(tab("a", "https://one.test/"), tab("b", "https://two.test/")) });
await row("an-empty-address-of-the-active-one", { ...one, controlled: tabs(tab("a", "", { active: true }), tab("b", "https://two.test/")), users: users({ id: "u", url: "https://user.test/" }) });

const address = (name, url) => row(name, { ...one, controlled: tabs(tab("a", url, { active: true })) });
await address("address-with-name-and-password", "https://name:word@one.test:8443/p?q=1#f");
await address("address-with-a-name-alone", "http://name@one.test/");
await address("address-in-need-of-normalising", "  HTTPS://ONE.test:443/a/../b c?x=y z  ");
await address("address-with-a-fragment-and-an-empty-query", "https://one.test/?#");
await address("address-of-an-international-host", "https://b\u00fccher.test/\u00e4");
await address("address-about-blank", "about:blank");
await address("address-about-with-more", "about:srcdoc?x#y");
await address("address-of-a-file", "file:///work/a.html");
await address("address-of-a-script", "javascript:void(0)");
await address("address-of-data", "data:text/plain,a");
await address("address-of-a-blob", "blob:https://one.test/1");
await address("address-that-is-none", "one.test");
await address("address-without-a-host", "https://");
await address("address-of-4096-units", `https://one.test/${"a".repeat(4096 - 17)}`);
await address("address-of-4097-units", `https://one.test/${"a".repeat(4097 - 17)}`);
await address("address-that-is-short-enough-without-its-name", `https://name:word@one.test/${"a".repeat(4096 - 17)}`);

const ascii = (value) => JSON.stringify(value).replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`);
const lines = rows.map(ascii);
const leaks = lines.filter((line) => /1TB|\/home\b|\/media\//.test(line)).length;
const summary = `rows ${rows.length}, leaks ${leaks}`;
if (process.argv[2] === "small") {
  for (const name of ["one-tab", "address-of-4096-units", "every-member"]) console.log(ascii(rows.find((found) => found.name === name)));
  console.log(summary);
} else if (process.argv[2] === "record") {
  if (taken || leaks > 0) {
    console.log(`not written: exists ${taken}, leaks ${leaks}`);
    process.exitCode = 1;
  } else {
    writeFileSync(out, `${lines.join("\n")}\n`);
    console.log(summary);
  }
}
