// What createMcpAdapterConnectionPool of the original (adapters/src/mcp/index.ts 210 to 223) hands
// to each adapter it builds and to the generic pool. No program is started and no address is
// opened: connectServer and close of the adapter's prototype are doubles that write down the
// members of the adapter; the last case runs the real ones on a server that is not enabled.
// Run: HOME=<lane scratch home> ./x js lanes/t23/mcp_adapter_pool_probe.ts [case]
import { writeFileSync } from "node:fs";
import {
  createMcpAdapter,
  createMcpAdapterConnectionPool,
} from "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/adapters/src/mcp/index.ts";

const only = process.argv[2];
const rows: string[] = [];
const seen: unknown[] = [];
const proto = Object.getPrototypeOf(createMcpAdapter({}));
const real = { connectServer: proto.connectServer, close: proto.close };

// An id is random: its place in the order of first sight stands for it.
const ids: string[] = [];
const mask = (value: unknown): unknown =>
  JSON.parse(
    JSON.stringify(value ?? null).replace(
      /[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/g,
      (id) => {
        if (!ids.includes(id)) ids.push(id);
        return `ID${ids.indexOf(id) + 1}`;
      },
    ),
  );

const double = () => {
  proto.connectServer = async function (name: string) {
    seen.push({
      server: name,
      clientName: this.clientName,
      clientVersion: this.clientVersion,
      env: this.env ?? null,
      workingDirectory: this.workingDirectory ?? null,
      connectionContext: this.connectionContext ?? null,
      logger: this.logger !== undefined,
      telemetry: this.telemetry !== undefined,
    });
    return { status: "connected", transport: "stdio", toolCount: 0, updatedAt: "T" };
  };
  proto.close = async () => {};
};

type Line = [string, string, unknown];
const makeLogger = (lines: Line[], own: Record<string, unknown> = {}): unknown => {
  const write = (level: string) => (message: string, context?: Record<string, unknown>) => {
    const { durationMs, ...rest } = { ...own, ...context } as Record<string, unknown>;
    lines.push([level, message, { ...rest, ...(durationMs === undefined ? {} : { durationMs: "N" }) }]);
  };
  return {
    debug: write("debug"),
    info: write("info"),
    warn: write("warn"),
    error: write("error"),
    child: (context: Record<string, unknown>) => makeLogger(lines, { ...own, ...context }),
  };
};

const stdio = { type: "stdio", command: "never-started" };
const record = async (name: string, run: () => Promise<Record<string, unknown>>) => {
  if (only && only !== name) return;
  ids.length = 0;
  seen.length = 0;
  double();
  rows.push(JSON.stringify({ case: name, ...(mask(await run()) as object) }));
};

const adapters = async (
  options: Record<string, unknown> | undefined,
  connects: Array<[string, Record<string, unknown>]>,
) => {
  const pool = createMcpAdapterConnectionPool(options as never);
  const lease = pool.acquireLease({ leaseId: "L", sessionId: "s1" });
  for (const [server, connect] of connects) {
    await lease.connectServer(server, stdio as never, connect as never);
  }
  const stats = pool.stats();
  await pool.close();
  return { adapters: [...seen], stats };
};

await record("no-options", () => adapters(undefined, [["one", {}]]));
await record("lease-directory", () =>
  adapters({ workingDirectory: "/options" }, [["one", { workingDirectory: "/lease" }]]),
);
await record("options-directory", () =>
  adapters({ workingDirectory: "/options" }, [["one", {}]]),
);
await record("empty-lease-directory", () =>
  adapters({ workingDirectory: "/options" }, [["one", { workingDirectory: "" }]]),
);
await record("client-and-env", () =>
  adapters({ clientName: "name", clientVersion: "1.2.3", env: { A: "1", B: "2" } }, [
    ["one", { workingDirectory: "/a" }],
    ["two", { workingDirectory: "/b" }],
    ["one", { workingDirectory: "/a" }],
  ]),
);
await record("logger-and-telemetry", async () => {
  const lines: Line[] = [];
  const calls: unknown[] = [];
  const telemetry = new Proxy({}, {
    get: (_target, name) => (input: unknown) => {
      calls.push([String(name), input ?? null]);
    },
  });
  const result = await adapters({ logger: makeLogger(lines), telemetry }, [["one", {}]]);
  return { ...result, lines, telemetry: calls };
});
await record("not-enabled", async () => {
  proto.connectServer = real.connectServer;
  proto.close = real.close;
  const pool = createMcpAdapterConnectionPool({ workingDirectory: "/options" });
  const lease = pool.acquireLease({ leaseId: "L" });
  const status = await lease.connectServer("one", { ...stdio, enabled: false } as never);
  const stats = pool.stats();
  await pool.close();
  return { status: { ...status, updatedAt: "T" }, stats, closed: pool.stats() };
});

const target = only ? `mcp_adapter_pool_probe.${only}.small.out` : "mcp_adapter_pool_probe.out";
writeFileSync(`${import.meta.dir}/${target}`, `${rows.join("\n")}\n`);
console.log(`${rows.length} rows, longest ${Math.max(...rows.map((row) => row.length))} bytes, in ${target}`);
