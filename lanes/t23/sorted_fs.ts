// node:fs for the probes, with a readdirSync that gives the names in node's order (sorted by
// bytes); bun gives them in the order of the file system.
import { readdirSync as unsorted } from "node:fs";
export * from "node:fs";
const nameOf = (entry: any): string => (typeof entry === "string" ? entry : entry.name);
export const readdirSync = (...args: any[]): any[] =>
  (unsorted as any)(...args).sort((a: any, b: any) => Buffer.compare(Buffer.from(nameOf(a)), Buffer.from(nameOf(b))));
