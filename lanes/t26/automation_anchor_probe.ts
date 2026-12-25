// What the original does with a schedule rule whose `anchorAt` is absent, null or a fraction: the
// service (packages/services/src/session/automationService.ts) over a repository that only records
// what it is handed. Its clock is fixed, so a row holds no instant of the run.
//
//   HOME=$PWD/lanes/t26/scratch/home TZ=UTC ./x js lanes/t26/automation_anchor_probe.ts small
//   HOME=$PWD/lanes/t26/scratch/home TZ=UTC ./x js lanes/t26/automation_anchor_probe.ts record
import { existsSync, writeFileSync } from "node:fs";

const PACKAGES = "/path/to/polybius-dev/ref/ZCodium-build/packages";
const { AutomationService } = await import(`${PACKAGES}/services/src/session/automationService.ts`);

const NOW = Date.UTC(2028, 0, 15, 12, 0, 0, 0);
Date.now = () => NOW;

const BASE = { interval: 2, hour: 9, minute: 30 };
const UNITS = [{ unit: "minute" }, { unit: "daily" }, { unit: "weekly", weekdays: [1] }];
const ANCHORS: Record<string, Record<string, unknown>> = {
  whole: { anchorAt: NOW - 90_000 }, absent: {}, null: { anchorAt: null }, fraction: { anchorAt: 1.5 },
};
const STORED = { ...BASE, unit: "daily", anchorAt: NOW - 86_400_000 };

async function handed(act: (repo: unknown) => Promise<unknown>) {
  const calls: unknown[] = [];
  const note = (method: string) => async (...given: unknown[]) => {
    calls.push({ method, given });
    return null;
  };
  const repo = {
    create: note("create"), update: note("update"),
    get: async () => ({ id: "a", cronExpr: "30 9 * * *", recurring: true, scheduleRule: STORED }),
  };
  let error: string | null = null;
  try {
    await act(repo);
  } catch (thrown) {
    error = String(thrown);
  }
  return { calls, error };
}

const small = process.argv[2] === "small";
const rows: Record<string, unknown>[] = [];
for (const unit of small ? UNITS.slice(1, 2) : UNITS) {
  for (const [anchor, change] of Object.entries(ANCHORS)) {
    const scheduleRule = { ...BASE, ...unit, ...change };
    const params = { cronExpr: "30 9 * * *", recurring: true, scheduleRule };
    for (const method of ["create", "update"]) {
      const answer = await handed((repo) => {
        const service = new AutomationService(repo as never);
        return method === "create"
          ? service.create(params as never)
          : service.update("a", { scheduleRule } as never);
      });
      rows.push({ kind: method, anchor, rule: scheduleRule, ...answer });
    }
  }
}
const text = `${[{ kind: "meta", rows: rows.length, now: NOW, stored: STORED }, ...rows]
  .map((row) => JSON.stringify(row)).join("\n")}\n`;
if (/[^\n\x20-\x7e]/.test(text)) throw new Error("a row is not ASCII");
if (small) {
  for (const row of rows) console.log(JSON.stringify(row).slice(0, 420));
} else if (process.argv[2] === "record") {
  const out = new URL("./automation_anchor_probe.out", import.meta.url).pathname;
  if (existsSync(out)) throw new Error("the record stands already");
  writeFileSync(out, text);
  console.log(`rows ${rows.length}, bytes ${text.length}`);
} else {
  throw new Error("small or record");
}
