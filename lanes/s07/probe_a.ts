// Lane s07 probe A: what zod 4 (packages/shared) computes for the small schema files.
// Run with `./x js lanes/s07/probe_a.ts` from the repository root.
const SHARED = "/path/to/polybius-dev/ZCodium/packages/shared/src";

const response = await import(`${SHARED}/project-access-token-response.ts`);
const show = (label: string, value: unknown) => console.log(`${label} ${JSON.stringify(value)}`);

for (const input of [200, 0, "200", "0", 1, "1", 200.5, null, "", true]) {
  const result = response.projectTokenSuccessCodeSchema.safeParse(input);
  show(`success-code ${JSON.stringify(input)}`, result.success ? { data: result.data } : result.error.issues);
}
console.log(response.projectTokenSuccessCodeSchema.safeParse(1).error.message);
