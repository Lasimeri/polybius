// Lane t23 run 16: the ORIGINAL's listMcpServerStatuses (bootstrap/src/mcp-config.ts lines 64 to 93)
// and, over it, listMcpServers and connectMcpServer of createSessionFacade (app/session-facade.ts).
// No server starts: the port is absent or an object of this script that answers a fixed table.
// One JSON object per case: { name, servers, untrusted, live, answer }; `servers` and `live` are
// lists of [name, value], so that their order is in the record; `live` null: no port, "throws": a
// port whose status() fails; `answer` is the list of [name, status] in the order of the original's
// object, or { error }. Times that the original takes from the clock are written NOW.
// Printed: one line. Run: HOME=$PWD/lanes/t23/scratch/home ./x js lanes/t23/mcp_statuses_probe.ts
import { writeFileSync } from "node:fs";

const ROOT = "/path/to/polybius-dev/ref/ZCodium-build";
const REPO = "/path/to/polybius-dev/Rust-Port";
if (process.cwd() !== REPO) throw new Error("run from Rust-Port");
const SRC = `${ROOT}/apps/zcode-cli/packages/bootstrap/src`;
// bun has no `node:sea`; a module of the import closure only asks whether it runs as one.
Bun.plugin({
  setup(build) {
    build.module("node:sea", () => ({
      exports: { isSea: () => false, getAsset: () => undefined, getRawAsset: () => undefined },
      loader: "object",
    }));
  },
});
const { listMcpServerStatuses } = await import(`${SRC}/mcp-config.ts`);
const { createSessionFacade } = await import(`${SRC}/app/session-facade.ts`);

const AT = "2026-01-02T03:04:05.006Z";
const stdio = (more = {}) => ({ type: "stdio", command: "some-server", ...more });
const live = (status: string, more = {}) => ({ status, transport: "stdio", toolCount: 3, updatedAt: AT, ...more });
type Entries = [string, unknown][];
type Case = { name: string; servers: Entries; untrusted?: string[]; live?: Entries | "throws" | null };
const three: Entries = [["on", stdio()], ["off", stdio({ enabled: false })], ["broken", stdio({ command: "no-such-program" })]];
const cases: Case[] = [
  { name: "no-port", servers: three },
  { name: "nothing", servers: [] },
  { name: "port-knows-none", servers: three, live: [] },
  { name: "port-knows-some", servers: three, live: [["broken", live("failed", { toolCount: 0, error: "spawn failed", failureKind: "process_start_failed" })], ["on", live("connected")]] },
  { name: "live-wins-over-off", servers: three, live: [["off", live("connected")]] },
  { name: "live-only", servers: [["b", stdio()]], live: [["z", live("connected")], ["a", live("connecting")], ["b", live("connected")]] },
  { name: "enabled-true", servers: [["on", stdio({ enabled: true })]] },
  { name: "transports", servers: [["web", { type: "http", url: "http://127.0.0.1:1/" }], ["events", { type: "sse", url: "http://127.0.0.1:1/", enabled: false }]] },
  { name: "untrusted", servers: three, untrusted: ["on", "off", "absent"] },
  { name: "untrusted-live", servers: three, untrusted: ["on"], live: [["on", live("connected")]] },
  { name: "retired-name", servers: [["computer-use", stdio()], ["on", stdio()]] },
  { name: "retired-name-live", servers: [["computer-use", stdio()], ["on", stdio()]], live: [["computer-use", live("connected")]] },
  { name: "retired-not-configured-live", servers: [["on", stdio()]], live: [["computer-use", live("connected")]] },
  { name: "retired-name-http", servers: [["computer-use", { type: "http", url: "http://127.0.0.1:1/" }]] },
  { name: "node-repl", servers: [["node_repl", stdio({ env: { ZCODE_PLUGIN_ID: "computer-use@zcode-plugins-official" } })], ["other", stdio({ env: { ZCODE_PLUGIN_ID: "computer-use@zcode-plugins-official" } })]] },
  { name: "order", servers: [["zeta", stdio()], ["Alpha", stdio()], ["mid", stdio()]] },
  { name: "port-throws", servers: three, live: "throws" },
];

const message = (error: unknown) => (error instanceof Error ? error.message : String(error));
const portOf = (value: Case["live"]) => {
  if (value === undefined || value === null) return undefined;
  return { status: async () => { if (value === "throws") throw new Error("status failed"); return Object.fromEntries(value); } };
};
const settle = async (ask: () => Promise<Record<string, any>>) => {
  try {
    const statuses = await ask();
    return Object.entries(statuses).map(([name, status]) => [name, { ...status, updatedAt: status.updatedAt === AT ? AT : "NOW" }]);
  } catch (error) {
    return { error: message(error) };
  }
};
const rows: string[] = [];
let different = 0;
for (const one of cases) {
  const servers = Object.fromEntries(one.servers) as any;
  const untrusted = new Set(one.untrusted ?? []);
  const port = portOf(one.live) as any;
  const answer = await settle(() => listMcpServerStatuses(port, servers, untrusted));
  const facade = createSessionFacade({ configResult: { config: { ui: { locale: "en-US" } } }, mcpPort: port, configuredMcpServers: servers, untrustedProjectMcpServers: untrusted } as any);
  const throughFacade = await settle(() => facade.listMcpServers());
  if (JSON.stringify(answer) !== JSON.stringify(throughFacade)) different += 1;
  rows.push(JSON.stringify({ name: one.name, servers: one.servers, untrusted: one.untrusted ?? [], live: one.live ?? null, answer }));
}
const text = rows.join("\n") + "\n";
if (/[^\x20-\x7e\n]/.test(text)) throw new Error("the record is not ASCII");
writeFileSync(`${REPO}/lanes/t23/mcp_statuses_probe.out`, text);
console.log(`${rows.length} cases, ${different} answered differently by the facade`);
