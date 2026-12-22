// What the original's NodeSessionMailboxAdapter answers for a fixed scratch mailbox.
// Run: HOME=$PWD/lanes/t20/scratch/home ./x js lanes/t20/mailbox_probe.ts
// The Rust test (crates/zc-adapters/src/mailbox/index.rs) builds the same mailbox.
import { mkdirSync, writeFileSync, existsSync, renameSync, readdirSync, statSync } from "node:fs";
import { join, relative } from "node:path";
import { createNodeSessionMailboxAdapter } from "/path/to/polybius-dev/Source_Examples/ZCodium/apps/zcode-cli/packages/adapters/src/mailbox/index.ts";

const base = join(process.cwd(), "lanes/t20/scratch");
const root = join(base, "mailbox");
if (existsSync(root)) renameSync(root, join(base, `mailbox-old-${Date.now()}`));
mkdirSync(root, { recursive: true });

function envelope(id: string): string {
  return `{"version":1,"messageId":"${id}","fromSessionId":"sess_from","toSessionId":"sess_to","content":"hello ${id}","createdAt":"2026-01-02T03:04:05.000Z"}`;
}
function put(session: string, name: string, content: string) {
  const dir = join(root, session, "unread");
  mkdirSync(dir, { recursive: true });
  writeFileSync(join(dir, name), content);
}
function tree(): string {
  const out: string[] = [];
  const walk = (dir: string) => {
    for (const name of readdirSync(dir)) {
      const path = join(dir, name);
      const rel = relative(root, path);
      if (statSync(path).isDirectory()) {
        out.push(`${rel}/`);
        walk(path);
      } else out.push(rel);
    }
  };
  walk(root);
  return out.sort().join(",");
}

for (const name of ["003.json", "001.json", "002.json", "010.json", "note.txt"]) {
  put("sess_a", name, envelope(name.replace(/\.json$/, "")));
}
put("sess_b", "001.json", "{not json");
put("sess_c", "001.json", '{"version":2}');
put("sess_d", "001.json", envelope("one").replace('"version":1', '"version":1.0'));

const adapter = createNodeSessionMailboxAdapter({ rootDir: root });
const calls: [string, string, number | undefined][] = [
  ["first two", "sess_a", 2],
  ["negative limit", "sess_a", -1],
  ["the rest", "sess_a", undefined],
  ["empty", "sess_a", undefined],
  ["new session", "sess_new.x-y_z", undefined],
  ["bad json", "sess_b", undefined],
  ["bad envelope", "sess_c", undefined],
  ["version 1.0", "sess_d", 0],
  ["bad id", "../sess_a", undefined],
  ["version 1.0 drained", "sess_d", undefined],
];
for (const [name, sessionId, limit] of calls) {
  let outcome: string;
  try {
    const messages = await adapter.drainUnread({ sessionId: sessionId as never, limit });
    outcome = `ok ${messages.map((m) => m.messageId).join(",")}`;
  } catch (error) {
    const e = error as Error;
    outcome = e.name === "SyntaxError" ? "error SyntaxError" : `error ${e.name}: ${e.message}`;
  }
  console.log(`${name}\t${outcome}\t${tree()}`);
}
