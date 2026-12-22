// Lane t23 run 3: the distinct key orders in status_events_probe.out, per event type, without the
// values (the record itself is 110 KB). `./x js lanes/t23/key_orders.ts`; prints about 30 lines.
import { readFileSync } from "node:fs";
const rows = readFileSync(`${process.cwd()}/lanes/t23/status_events_probe.out`, "utf8").trim().split("\n").map((l) => JSON.parse(l));
const orders = new Map<string, Set<string>>();
const base = Object.keys(rows[0][2]);
const shape = (value: unknown): string => value && typeof value === "object" && !Array.isArray(value)
  ? `{${Object.entries(value).map(([k, v]) => (k === "requestHeaders" || k === "responseHeaders" ? k : k + shape(v))).join(" ")}}` : "";
for (const [kind, name, event] of rows) {
  if (kind !== "event") continue;
  const cut = Object.keys(event).findIndex((key, i) => key !== base[i]);
  const prefix = Object.keys(event).slice(0, cut < 0 ? undefined : cut);
  const rest = Object.entries(event).slice(prefix.length).map(([k, v]) => k + shape(v)).join(" ");
  const line = `${event.type} | shares ${prefix.length} (to ${prefix.at(-1)}) | ${rest}`;
  orders.set(line, (orders.get(line) ?? new Set()).add(name));
}
console.log("base:", Object.entries(rows[0][2]).map(([k, v]) => k + shape(v)).join(" "));
for (const [line, names] of orders) console.log(`${line} <- ${[...names].join(", ")}`);
