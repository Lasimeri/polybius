// Lane t4: the built-in provider definitions the original ships (config/provider/zcode-builtin.json
// of the reference build) as DATA: top-level shape, and per provider its id, name, api type, the
// host of every URL it names, its model count and access type. Reads one file of the reference
// tree, contacts nothing. Run: env -i HOME=$PWD/lanes/t4/scratch/data-home PATH=$PATH ./x js lanes/t4/builtin_providers_probe.ts
import { readFileSync } from "node:fs";
import { REF } from "./guard.ts";

const file = `${REF}/config/provider/zcode-builtin.json`;
const text = readFileSync(file, "utf8");
const data = JSON.parse(text) as Record<string, unknown>;
console.log(`bytes\t${text.length}\ttop-level keys\t${Object.keys(data).join(",")}`);
const shape = (v: unknown, depth = 0): string =>
  Array.isArray(v) ? `[${v.length}]` : typeof v === "object" && v !== null && depth < 2
    ? `{${Object.keys(v).slice(0, 12).map((k) => `${k}:${shape((v as Record<string, unknown>)[k], depth + 1)}`).join(",")}}`
    : typeof v;
for (const [k, v] of Object.entries(data)) console.log(`shape\t${k}\t${shape(v).slice(0, 600)}`);
const hosts = (v: unknown): string[] => {
  const s = JSON.stringify(v);
  return [...new Set([...s.matchAll(/https?:\/\/([^/"\\]+)/g)].map((m) => m[1]!))];
};
const findProviders = (v: unknown): Array<[string, Record<string, unknown>]> => {
  if (typeof v !== "object" || v === null) return [];
  const o = v as Record<string, unknown>;
  for (const key of ["templateRules", "providers", "providerTemplates", "templates"]) {
    const p = o[key];
    if (Array.isArray(p)) return p.map((x, i) => [String((x as Record<string, unknown>).templateId ?? (x as Record<string, unknown>).providerId ?? (x as Record<string, unknown>).id ?? i), x as Record<string, unknown>]);
    if (p && typeof p === "object") return Object.entries(p as Record<string, Record<string, unknown>>);
  }
  for (const child of Object.values(o)) {
    const found = findProviders(child);
    if (found.length) return found;
  }
  return [];
};
const providers = findProviders(data);
console.log(`providers\t${providers.length}`);
for (const [id, p] of providers) {
  const cfg = (p.config ?? p) as Record<string, unknown>;
  const api = (cfg.api ?? {}) as Record<string, unknown>;
  const access = (cfg.access ?? {}) as Record<string, unknown>;
  const models = (cfg.models ?? cfg.personalModelIds ?? cfg.modelOrder ?? p.models) as unknown;
  const modelCount = Array.isArray(models) ? models.length : models && typeof models === "object" ? Object.keys(models).length : 0;
  console.log(`provider\t${id}\t${p.providerName ?? p.name ?? cfg.name ?? ""}\tapi=${api.type ?? ""}\taccess=${access.type ?? ""}\tgroup=${cfg.group ?? ""}\tmodels=${modelCount}\thosts=${hosts(p).join(" ")}`);
}
console.log(`all hosts\t${hosts(data).join(" ")}`);
