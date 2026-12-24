// Lane t18: rows of the original's adapters/src/browser/snapshot.ts, from its compiled form (dist) under
// node with a scripted library (browser_script.mjs). No browser, no network. What collectSnapshot does in
// a web page is not recorded; its text is, as the page receives it (the row "texts").
// Run: HOME=$PWD/lanes/t18/scratch/home /usr/bin/node lanes/t18/browser_snapshot_probe.mjs
import { writeFileSync } from "node:fs";
import { asLine, guard, scriptedLibrary } from "./browser_script.mjs";

const { here, adapter } = guard("browser_snapshot_probe");
const { captureManagedCdpSnapshot, resolveSnapshotElement, resolveSnapshotRef } = await import(`${adapter}/snapshot.js`);
const lines = [];
const texts = [];

const throws = (message, name) => [{ throws: { message, ...(name ? { name } : {}) } }];
const value = (it) => [{ value: it }];
const objects = (...names) => names.map((object) => ({ object }));
const taken = (title) => ({
  url: "http://127.0.0.1/", title,
  elements: [{
    ref: "e1", tag: "a", role: "link", name: "Go \u00fcber", text: "Go", value: "v", disabled: true, checked: false, selector: "#go",
    xpath: "/html[1]/body[1]/a[1]", rect: { x: 1, y: -2, width: 3, height: 4 }, inViewport: true, parentRef: "e0", attributes: { id: "go", href: "/x" },
  }, { ref: "e2", tag: "div", selector: "body", xpath: "/", rect: { x: 0, y: 0, width: 0, height: 0 }, inViewport: false }],
  truncated: false, dom: [{ tag: "h1", depth: 1, inViewport: true, ref: "e1", role: "heading", name: "n", text: "t", attributes: { title: "x" } }], domTruncated: true,
});
/** The answers of one capture whose handles have the names `${set}.0`, `${set}.1` and so on. */
const capture = (set, handles, more = {}) => ({
  [`${set}.getProperty`]: Array.from({ length: 6 }, () => objects(`${set}-snapshot`, `${set}-refs`)).flat(),
  [`${set}-snapshot.jsonValue`]: value(taken(set)),
  [`${set}-refs.getProperties`]: [{ entries: Object.entries(handles).map(([key, name]) => [key, { object: name }]) }],
  ...Object.fromEntries([set, `${set}-snapshot`, `${set}-refs`].map((name) => [`${name}.dispose`, [{}]])),
  ...Object.fromEntries(Object.values(handles).flatMap((name) => [
    [`${name}.asElement`, [{ object: name }]], [`${name}.dispose`, [{}]], [`${name}.evaluate`, value(true)],
    [`${name}.scrollIntoViewIfNeeded`, [{}]], [`${name}.boundingBox`, value({ x: 10, y: 20, width: 30, height: 41 })],
  ])),
  ...more,
});

async function run(name, script, steps) {
  const library = scriptedLibrary(script, texts);
  const work = {
    capture: ({ page, maxElements, includeHidden }) =>
      captureManagedCdpSnapshot(library.object(page), maxElements, includeHidden),
    element: async ({ page, ref }) => library.nameOf(await resolveSnapshotElement(library.object(page), ref)),
    point: ({ page, ref }) => resolveSnapshotRef(library.object(page), ref),
  };
  const done = [];
  for (const one of steps) {
    try {
      done.push({ ...one, value: (await work[one.do](one)) ?? null });
    } catch (error) {
      done.push({ ...one, error: { name: error.name, message: error.message } });
    }
  }
  lines.push(asLine({ kind: "snapshot", name, script, steps: done, log: library.log }));
}
const take = (more = {}, page = "page") => ({ do: "capture", page, ...more });
const element = (ref, page = "page") => ({ do: "element", page, ref });
const point = (ref, page = "page") => ({ do: "point", page, ref });
const both = { 0: "a0", 1: "a1", length: "a2" };
const noElement = { "a2.asElement": value(null) };
const one = { "page.evaluateHandle": objects("a"), ...capture("a", both, noElement) };

await run("the options", one, [
  take(), take({ maxElements: 0 }), take({ maxElements: -4 }), take({ maxElements: 2.7 }), take({ maxElements: 0.5, includeHidden: true }),
  take({ maxElements: 100000, includeHidden: false }),
]);
await run("the refs of a page", one, [element("e1"), take(), element("e1"), element("e2"), element("e3"), element("e0"), element(""), element("e1", "other"), point("e1"), point("e2"), point("e3")]);
await run("a new snapshot replaces the refs", { "page.evaluateHandle": objects("a", "b"), ...capture("a", both, noElement), ...capture("b", { 0: "b0" }) }, [
  take(), element("e2"), take(), element("e1"), element("e2"),
]);
await run("two pages", { "page.evaluateHandle": objects("a"), "other.evaluateHandle": objects("b"), ...capture("a", both, noElement), ...capture("b", { 0: "b0" }) }, [
  take(), take({}, "other"), element("e1"), element("e1", "other"), element("e2", "other"),
]);
await run("keys that are no index", { "page.evaluateHandle": objects("a"), ...capture("a", { "-1": "a0", "07": "a1", " 1": "a2", "1x": "a3", 11: "a4", "": "a5" }) }, [
  take(), element("e8"), element("e12"), element("e0"), element("e2"),
]);
await run("elements that are gone", { "page.evaluateHandle": objects("a"), ...capture("a", { 0: "a0", 1: "a1", 2: "a2" }, { "a0.evaluate": value(false), "a1.evaluate": throws("Execution context was destroyed"), "a2.evaluate": [{}] }) }, [
  take(), element("e1"), element("e2"), element("e3"), point("e1"),
]);
const boxes = [
  { x: 0, y: 0, width: 1, height: 3 }, { x: -1, y: -2, width: 1, height: 1 }, { x: 0.2, y: 0.49999999999999994, width: 0.5, height: 0 }, { x: -7.5, y: 2.5, width: 0, height: 0 },
  { x: 1e9, y: 33.3, width: 7, height: 0.4 },
];
await run("the middle of a box", { "page.evaluateHandle": objects("a"), ...capture("a", { 0: "a0" }, { "a0.boundingBox": [...boxes.map((box) => ({ value: box })), { value: null }, ...throws("no box")] }) }, [
  take(), ...boxes.map(() => point("e1")), point("e1"), point("e1"),
]);
await run("an element that cannot be scrolled to", { "page.evaluateHandle": objects("a"), ...capture("a", { 0: "a0" }, { "a0.scrollIntoViewIfNeeded": throws("Timeout 30000ms exceeded", "TimeoutError") }) }, [take(), point("e1")]);
await run("a page that is gone", { "page.evaluateHandle": throws("Target closed", "TargetClosedError") }, [take(), element("e1")]);
// A second capture that fails at each of its calls, after a first one that did not.
const second = (more) => ({ "page.evaluateHandle": objects("a", "b"), ...capture("a", { 0: "a0", 1: "a1" }), ...capture("b", { 0: "b0", length: "b1" }, { "b1.asElement": value(null), ...more }) });
for (const key of ["b.getProperty", "b-snapshot.jsonValue", "b-refs.getProperties", "b1.dispose", "a0.dispose", "a1.dispose", "b-snapshot.dispose", "b-refs.dispose", "b.dispose"]) {
  await run(`a second capture without ${key}`, second({ [key]: throws(`no ${key}`) }), [take(), take(), element("e1"), element("e2")]);
}
await run("a second capture that fails twice", second({ "a0.dispose": throws("first"), "a1.dispose": throws("second") }), [take(), take(), element("e1")]);
lines.unshift(asLine({ kind: "texts", texts }));

writeFileSync(`${here}/browser_snapshot_probe.out`, `${lines.join("\n")}\n`);
console.log(`browser_snapshot_probe: ${lines.length} lines, ${texts.length} texts`);
