// Lane t18: rows of the original's core/src/browser-client/{result,selection}.ts. No browser, no
// network: pure functions alone, every address is only a text. One JSON object per line, ASCII.
// Run: HOME=$PWD/lanes/t18/scratch/home ./x js lanes/t18/browser_selection_probe.ts
import "./home_guard.ts";
import { writeFileSync } from "node:fs";

const source = `${import.meta.dir}/../../../ref/ZCodium-build/apps/zcode-cli/packages/core/src/browser-client`;
const { base64ToBytes, expectOk, expectPayload } = await import(`${source}/result.ts`);
const { selectBrowserForUrl, selectDefaultBrowser, selectTabForUrl } = await import(`${source}/selection.ts`);

const lines: string[] = [];
const row = (kind: string, fields: Record<string, unknown>) =>
  lines.push(
    JSON.stringify({ kind, ...fields }).replace(
      /[\u007f-\uffff]/g,
      (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`,
    ),
  );
const outcome = (work: () => unknown) => {
  try {
    const value = work();
    return { value: value === undefined ? "UNDEFINED" : value };
  } catch (error: any) {
    const { name, message, code, command, result } = error;
    return { error: { name, message, code, command, result } };
  }
};

// result.ts
for (const text of [
  "", "aGVsbG8=", "aGVsbG8", "aGVs\nbG8=", " aGVsbG8= ", "aGVs=bG8=", "-_-_", "+/+/", "a", "ab", "abc", "ab==cd",
  "a*b*c*d", "\u00e9aGVs", "====",
])
  row("base64", { text, bytes: Array.from(base64ToBytes(text)) });

const command = { method: "navigate", url: "http://127.0.0.1/" };
const results: Record<string, unknown>[] = [
  { ok: true, elapsedMs: 1 },
  { ok: true, elapsedMs: 2, error: { code: "timeout", message: "late" } },
  { ok: false, elapsedMs: 3 },
  { ok: false, elapsedMs: 4, error: { code: "timeout", message: "late" } },
  { ok: false, elapsedMs: 5, error: { code: "ref_not_found", message: "" } },
  { ok: false, elapsedMs: 6, error: { code: "cancelled", message: "off", sideEffect: "uncertain" }, value: null },
];
for (const result of results) {
  row("expectOk", { command, result, ...outcome(() => expectOk(command, result)) });
  for (const payload of ["UNDEFINED", null, "text", 0])
    row("expectPayload", {
      command, result, payload, name: "image",
      ...outcome(() => expectPayload(command, result, payload === "UNDEFINED" ? undefined : payload, "image")),
    });
}

// selection.ts
const metadatas: [string, Record<string, string> | undefined][] = [
  ["cdp", undefined],
  ["cdp", { preferred: "true" }],
  ["extension", undefined],
  ["extension", { preferred: "false", preferredInstance: "", profileIsLastUsed: "TRUE", profileOrdering: "1" }],
  ["extension", { preferred: "true" }],
  ["extension", { preferredInstance: "true" }],
  ["extension", { profileIsLastUsed: "true" }],
  ["extension", { profileOrdering: "0" }],
  ["iab", undefined],
  ["iab", { preferred: "true" }],
];
const infos = metadatas.map(([type, metadata], index) => ({
  id: `b${index}`, generation: 1, type, name: `n${index}`, capabilities: {}, ...(metadata ? { metadata } : {}),
}));
row("infos", { infos });
const pick = (indexes: number[]) => indexes.map((index) => infos[index]);
const at = (value: any) => (value === undefined ? "-" : value.id.slice(1));
row("default", { order: [], value: at(selectDefaultBrowser([])) });
let pairs = "";
for (let a = 0; a < infos.length; a++) for (let b = 0; b < infos.length; b++) pairs += at(selectDefaultBrowser(pick([a, b])));
row("defaultPairs", { value: pairs });
for (const order of [[0, 2, 4, 8], [0, 3, 7, 5], [3, 2, 1, 0], [9, 8, 4], [1, 0]])
  row("default", { order, value: at(selectDefaultBrowser(pick(order))) });

const urls = [
  "http://example.test/a", "http://EXAMPLE.test/a#x", "http://example.test:80/a#", "http://example.test:8080/a",
  "https://example.test/a", "http://example.test/a?q=1", "http://example.test/a?", "http://example.test/b",
  "http://user:pw@example.test/a", "http://sub.example.test/", "http://deep.sub.example.test/a", "http://notexample.test/",
  "http://test/", "http://localhost:3000/", "http://a.localhost/", "http://b.a.localhost/", "http://127.0.0.1/a",
  "http://127.1/a#h", "http://[::1]/", "http://[0:0::1]:80/", "foo://127.0.0.1/", "foo://x.127.0.0.1/", "foo://Example.test/a",
  "file:///a/b", "file:///a/c", "about:blank", "about:blank#x", "data:text/plain,x y#z", "data:text/plain,x y  #z",
  "mailto:a@b.test", "blob:http://example.test/x", "foo:http://example.test/x", "http://b\u00fccher.test/", "http://xn--bcher-kva.test/",
  "http://example.test./a", "  http://example.test/a  ", "", "not a url", "http://", "http://1.127.0.0.1/", "/a",
];
row("urls", { urls });
const tabsAt = (value: any) => (value === undefined ? "-" : String(value.at));
for (let target = 0; target < urls.length; target++) {
  const first = outcome(() => selectTabForUrl(urls[target], []));
  if ("error" in first) {
    row("badTarget", {
      target, tab: first.error,
      browser: (outcome(() => selectBrowserForUrl(pick([0, 1]), urls[target], new Map())) as any).error,
      single: at(selectBrowserForUrl(pick([2]), urls[target], new Map())),
    });
    continue;
  }
  let browsers = "";
  const tabs = ["", "", "", ""];
  for (let a = 0; a < urls.length; a++)
    for (let b = 0; b < urls.length; b++) {
      browsers += at(selectBrowserForUrl(pick([0, 1]), urls[target], new Map([["b0", [urls[a]]], ["b1", [urls[b]]]])));
      [[], [0], [1], [0, 1]].forEach((active, index) => {
        const list = [a, b].map((url, at) => ({ at, url: urls[url], ...(active.includes(at) ? { active: true } : {}) }));
        tabs[index] += tabsAt(selectTabForUrl(urls[target], list));
      });
    }
  row("matrix", { target, browsers, tabs });
  row("withIab", { target, value: at(selectBrowserForUrl(pick([0, 4, 9, 8]), urls[target], new Map([["b0", urls]]))) });
}

row("noTabUrl", { value: tabsAt(selectTabForUrl(urls[0], [{ at: 0 }, { at: 1, url: "", active: true }] as any)) });
row("falseActive", {
  value: tabsAt(selectTabForUrl(urls[0], [{ at: 0, url: urls[0], active: false }, { at: 1, url: urls[0] }] as any)),
});
const browserCases: [number[], string, Record<string, string[]>][] = [
  [[], "http://example.test/", {}],
  [[], "not a url", {}],
  [[0, 8], "http://localhost:1/", {}],
  [[0, 8], "http://localhost:1/", { b0: ["http://localhost:1/"] }],
  [[0, 2, 4], "http://localhost:1/", { b0: ["http://localhost:2/"] }],
  [[0, 2, 4], "http://localhost:1/", {}],
  [[0, 2, 4], "http://example.test/", { b0: ["http://example.test/"], b2: ["http://example.test/"], b4: ["http://example.test/"] }],
  [[0, 2, 4], "http://example.test/", { b0: ["http://example.test/"], b4: ["http://example.test/z"] }],
  [[2, 3], "http://example.test/", { b2: ["http://example.test/"], b3: ["http://example.test/"] }],
  [[0, 1], "http://a.example.test/", { b0: ["not a url", "http://example.test/"], b1: ["", "http://other.test/", "http://a.example.test/q"] }],
  [[0, 1], "http://a.example.test/", { b9: ["http://a.example.test/"] }],
  [[1, 0], "http://other.test/", { b0: ["not a url"] }],
];
for (const [order, target, tabs] of browserCases)
  row("browser", {
    order, target, tabs,
    ...outcome(() => at(selectBrowserForUrl(pick(order), target, new Map(Object.entries(tabs))))),
  });

writeFileSync(`${import.meta.dir}/browser_selection_probe.out`, `${lines.join("\n")}\n`);
console.log(`browser_selection_probe: ${lines.length} lines`);
