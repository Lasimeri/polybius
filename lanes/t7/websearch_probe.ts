// handlers/websearch.ts, websearch-results.ts and tool-search.ts: description, output, model text.
// Run from lanes/t7/scratch: HOME=$PWD ../../../x js /path/to/polybius-dev/Rust-Port/lanes/t7/websearch_probe.ts
const C = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const ws = await import(`${C}/core/src/tool/handlers/websearch.ts`);
const wr = await import(`${C}/core/src/tool/handlers/websearch-results.ts`);
const ts = await import(`${C}/core/src/tool/handlers/tool-search.ts`);

const show = (label: string, value: unknown) => console.log(`${label}\t${JSON.stringify(value ?? null)}`);
show("desc", ws.webSearchToolEntry.metadata.description.split("\n").length);
const result = {
  text: "  See [Doc A](https://a.example/x) and ![img](https://img.example/i.png) and [B](http://B.example/y).  ",
  finishReason: "stop",
  usage: { inputTokens: 3, serverToolUse: { webSearchRequests: 2 } },
  sources: [{ type: "source", sourceType: "url", url: "https://src.example/s", title: "Src" },
            { type: "source", sourceType: "document", url: "https://doc.example", title: "D" }],
  toolResults: [{ id: "t", name: "web_search", input: {}, output: [
    { type: "web_search_result", url: "https://a.example/x", title: "A", pageAge: "1d" },
    { type: "other", url: "https://skip.example" },
    { content: [{ url: "https://c.example/z", title: "" }] },
    { sources: [{ url: "https://A.EXAMPLE/x" }] },
  ] }],
};
const out = wr.buildWebSearchOutput({ query: "q" }, result, Date.now());
delete out.durationMs;
show("out", out);
show("fmt", wr.formatWebSearchModelContent({ ...out, durationMs: 1 }));
show("fmtEmpty", wr.formatWebSearchModelContent({ query: "z", results: [], sources: [], durationMs: 0 }));
show("fmtBad", wr.formatWebSearchModelContent({ nope: 1 }));
let thrown = "";
try { await ws.webSearchToolEntry.handler({ query: "q" }, { toolCallId: "c1" }); } catch (err) { thrown = `${(err as any).type}|${(err as Error).message}|${(err as any).recoverable}`; }
show("noModel", thrown);
thrown = "";
try { await ws.webSearchToolEntry.handler({ query: "q" }, { toolCallId: "c1", model: { properties: {} } }); } catch (err) { thrown = `${(err as any).type}|${(err as Error).message}|${(err as any).recoverable}`; }
show("noNative", thrown);
thrown = "";
try { await ts.toolSearchToolEntry.handler({ query: "x" }, {}); } catch (err) { thrown = (err as Error).message; }
show("tsOff", thrown);
const catalog = [
  { name: "Alpha", description: "alpha tool", deferred: true },
  { name: "Beta", description: "beta tool", deferred: true },
  { name: "Read", description: "read files", deferred: false },
];
show("tsSel", await ts.toolSearchToolEntry.handler({ query: "select:Beta,Alpha", max_results: 5 }, { toolSearch: { enabled: true, catalog } }));
show("tsFmt", ts.toolSearchToolEntry.formatModelContent({ query: "q", matches: ["Beta"], total_deferred_tools: 2 }));
show("tsFmt0", ts.toolSearchToolEntry.formatModelContent({ query: "q", matches: [], total_deferred_tools: 2 }));
