// Lane t8: memory/origin-session.ts.
// Run (working directory lanes/t8/scratch): ../../../x js <absolute path of this file>
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const O = await import(`${R}/core/src/memory/origin-session.ts`);
const out = (label: string, value: unknown) => console.log(`${label}\t${JSON.stringify(value)}`);
const s = (content: string, filePath = "/m/a.md", memoryRoot: string | undefined = "/m") => O.stampMemoryOriginSessionId({ content, filePath, memoryRoot, sessionId: "sess-1" });
out("lf", s("---\nname: foo\nmetadata:\n  type: user\n---\nbody\n"));
out("crlf", s(String.fromCodePoint(0xfeff) + "---\r\nname: foo\r\nmetadata:\r\n  type: user\r\n---\r\nbody\r\n"));
out("eof", s("---\nmetadata: {}\n---"));
out("dash_inside", s("---\nmetadata:\n  type: user\nnote: a\n---x\n---\nrest"));
out("no_meta", s("---\nname: foo\n---\nbody"));
out("has_origin", s("---\nmetadata:\n  originSessionId: abc\n---\n"));
out("empty_origin", s("---\nmetadata:\n  originSessionId: \"\"\n  node_type: old\n---\n"));
out("not_md", s("---\nmetadata: {}\n---\n", "/m/a.txt"));
out("outside", s("---\nmetadata: {}\n---\n", "/n/a.md"));
out("no_root", O.stampMemoryOriginSessionId({ content: "---\nmetadata: {}\n---\n", filePath: "/m/a.md", memoryRoot: undefined, sessionId: "sess-1" }));
out("empty_root", s("---\nmetadata: {}\n---\n", "/m/a.md", ""));
out("no_front", s("name: x\n"));
out("bad_yaml", s("---\nname: [x\n---\n"));
out("unclosed", s("---\nmetadata: {}\n"));
