// node:fs/promises for the probes, with a readdir that gives the names in node's order (sorted by
// bytes); bun gives them in the order of the file system.
import { readdir as unsorted } from "node:fs/promises";
export * from "node:fs/promises";
const nameOf = (entry: any): string => (typeof entry === "string" ? entry : entry.name);
export const readdir = async (...args: any[]): Promise<any[]> =>
  (await (unsorted as any)(...args)).sort((a: any, b: any) => Buffer.compare(Buffer.from(nameOf(a)), Buffer.from(nameOf(b))));
