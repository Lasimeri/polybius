// Lane t8, fourth brief addendum: subagent/persistent-memory-prompt.ts.
// Run (working directory lanes/t8/scratch): ../../../x js <absolute path of this file>
// Each line: label, UTF-16 length, FNV-1a 64 of the UTF-8 bytes, and the text's last 120 units.
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const P = await import(`${R}/core/src/subagent/persistent-memory-prompt.ts`);

const fnv = (text: string) => {
  let hash = 0xcbf29ce484222325n;
  for (const byte of new TextEncoder().encode(text)) {
    hash ^= BigInt(byte);
    hash = (hash * 0x100000001b3n) & 0xffffffffffffffffn;
  }
  return hash.toString(16).padStart(16, "0");
};
const out = (label: string, text: string) => console.log(`${label}\t${text.length}\t${fnv(text)}\t${JSON.stringify(text.slice(-120))}`);
out("user_empty", P.buildPersistentAgentMemoryPrompt({ indexContent: "", rootDir: "/m/agent", scope: "user" }));
out("project_index", P.buildPersistentAgentMemoryPrompt({ indexContent: `  - [A](a.md) ${String.fromCodePoint(0x2014)} hook\n`, rootDir: "/m/agent/", scope: "project" }));
out("local_blank", P.buildPersistentAgentMemoryPrompt({ indexContent: " \n\t ", rootDir: "rel", scope: "local" }));
out("head", P.buildPersistentAgentMemoryPrompt({ indexContent: "", rootDir: "/m/agent", scope: "user" }).slice(0, 200));
