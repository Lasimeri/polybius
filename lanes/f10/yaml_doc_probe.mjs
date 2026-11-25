// Observes the memory front matter stamping of origin-session.ts (parseDocument, set, toString)
// plus a few stringify and splitting cases, as Rust test vectors for crates/zc-libs/src/yaml.rs.
import { parseDocument, isMap, stringify } from "yaml";

function stamp(frontmatter, sessionId) {
  const document = parseDocument(frontmatter);
  if (document.errors.length > 0) return null;
  try {
    if (document.get("metadata", true) === undefined) document.set("metadata", {});
    const metadata = document.get("metadata", true);
    if (!isMap(metadata)) return null;
    const existing = metadata.get("originSessionId");
    if (typeof existing === "string" && existing.length > 0) return null;
    metadata.delete("node_type");
    metadata.items.unshift(document.createPair("node_type", "memory"));
    metadata.set("originSessionId", sessionId);
  } catch { return null; }
  return document.toString().replace(/\n$/u, "");
}

const docs = [
  "name: foo\ndescription: bar",
  "name: foo\n# comment\ndescription: bar\nmetadata:\n  type: user",
  "name: foo\nmetadata:\n  type: user\n  originSessionId: abc",
  "name: \"quoted\"\ndescription: 'single'\ntags: [a, b]",
  "description: |\n  line one\n  line two\nname: x",
  "a: 1\n\nb: 2",
  "metadata: {}",
  "metadata:",
  "metadata: 5",
  "name: x\nmetadata:\n  # keep me\n  type: feedback\n  extra: 1.50\n\nother: 0x1F",
  "name: x\ndescription: a very long description that goes on and on and on past the eighty column limit of the stringifier",
  "list:\n  - a\n  - b\nmetadata:\n  type: project # trailing",
  "# top comment\n\nname: x",
  "name: x # eol\nflag: True\nnothing: ~\nempty:",
  "name: [unterminated",
];
console.log("// stamp(front matter) -> Option<result>");
for (const d of docs) console.log(`    (${JSON.stringify(d)}, ${stamp(d, "sess-1") === null ? "None" : "Some(" + JSON.stringify(stamp(d, "sess-1")) + ")"}),`);

console.log("// toString of an unmodified parse");
for (const d of docs.slice(0, 14)) console.log(`    (${JSON.stringify(d)}, ${JSON.stringify(parseDocument(d).toString())}),`);

console.log("// stringify examples");
const values = [
  { name: "a", description: "Use when: needed", args: ["x", "y"], whenToUse: "multi\nline" },
  "plain", "needs: quote", 42, null, [], {}, [1, [2, 3], { a: 1 }], { a: { b: { c: [] } } },
  { mcpServers: [{ name: "srv", command: "run", args: ["--flag", "value with spaces"], env: { KEY: "v" } }] },
];
for (const v of values) console.log(`    (${JSON.stringify(v)}, ${JSON.stringify(stringify(v))}, ${JSON.stringify(stringify(v, { lineWidth: 0 }))}),`);
