// What the original's NodeFileLogger writes for a fixed script of calls, with the time fixed.
// Writes lanes/t20/logging_probe.out. The zone is a fixture, not this machine's.
// Run: TZ=Europe/Berlin HOME=$PWD/lanes/t20/scratch/home ./x js lanes/t20/logging_probe.ts
// Replayed by crates/zc-adapters/src/logging/index.rs (FakeClock at the same instant, zone
// Europe/Berlin passed as `tz`).
import { mkdirSync, existsSync, renameSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { Writable } from "node:stream";
// The ref/ZCodium-build tree equals Source_Examples (diff -rq of adapters/src is empty) and has
// the workspace packages linked, so `@zcode/*` imports resolve.
import { createNodeLoggerFactory } from "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/adapters/src/logging/index.ts";
const LogLevel = { Debug: 0 } as const;

let now = Date.parse("2026-03-10T05:30:00.250Z");
const RealDate = Date;
class FixedDate extends RealDate {
  constructor(...args: unknown[]) {
    if (args.length === 0) super(now);
    else super(...(args as []));
  }
  static now() {
    return now;
  }
}
globalThis.Date = FixedDate as DateConstructor;

if (Intl.DateTimeFormat().resolvedOptions().timeZone !== "Europe/Berlin") throw new Error("run it under TZ=Europe/Berlin");
const rows: string[] = [];
const record = join(process.cwd(), "lanes/t20/logging_probe.out");
const base = join(process.cwd(), "lanes/t20/scratch");
const root = join(base, "logging");
if (existsSync(root)) renameSync(root, join(base, `logging-old-${RealDate.now()}`));
mkdirSync(root, { recursive: true });
const logDir = join(root, "logs");

let consoleText = "";
const stream = new Writable({
  write(chunk, _encoding, callback) {
    consoleText += chunk.toString();
    callback();
  },
});

const factory = createNodeLoggerFactory({
  env: { ZCODE_RUNTIME_ENV: "test" },
  logDir,
  console: { stream },
});
const logger = factory.createLogger("core");
logger.debug("dropped");
logger.info("hello", { event: "e.one", attempt: 2, apiKey: "k" });
const child = logger.child({ traceId: "0123456789abcdef" as never, sessionId: "sess_1", module: "child.mod", a: 1 });
child.warn("careful", { a: 2, b: 3, status: "waiting", durationMs: 5 });
child.error("failed", new Error("outer", { cause: new Error("inner") }));
factory.setLevel(LogLevel.Debug);
now += 3_600_000;
factory.withContext({ turnId: "turn_1", x: [1] }).debug("late");

for (const name of readdirSync(logDir).sort()) {
  for (const line of readFileSync(join(logDir, name), "utf8").split("\n")) {
    if (line.length > 0) rows.push(`file\t${name}\t${line}`);
  }
}
for (const line of consoleText.split("\n")) if (line.length > 0) rows.push(`console\t${line}`);
rows.push(`logDir\t${factory.getLogDir() === logDir}`);
writeFileSync(record, `${rows.join("\n")}\n`);
console.log(`logging_probe: ${rows.length} lines`);
