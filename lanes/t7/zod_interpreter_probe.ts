// Which zod validates a contracts schema when a core handler calls its parse method?
const C = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const sr = await import(`${C}/contracts/src/tools/submit-result.ts`);
const rd = await import(`${C}/contracts/src/tools/read.ts`);
const show = (label: string, value: unknown) => console.log(`${label}\t${JSON.stringify(value)}`);
const s = sr.SubmitResultInputSchema;
show("schemaIsZod3", { hasDef: "_def" in s, typeName: s._def?.typeName ?? null, hasZod4Core: "_zod" in s });
show("submitEmpty", s.safeParse({}));
const key = Object.keys(rd).find((k) => /InputSchema$/.test(k) && typeof rd[k]?.safeParse === "function")!;
const bad = rd[key].safeParse({});
show("readSchemaName", key);
show("readEmptyIssues", bad.success ? "accepted" : bad.error.issues);
