import { z } from "zod";
import { zodToJsonSchema } from "zod-to-json-schema";
const s = z.object({ a: z.string().min(1), b: z.number().int().optional() }).strict();
console.log(JSON.stringify(zodToJsonSchema(s)));
console.log(JSON.stringify(s.safeParse({ a: "", c: 1 }).error.issues));
try { await fetch("https://example.org/"); console.log("NETWORK REACHED"); } catch (e) { console.log("network blocked"); }
