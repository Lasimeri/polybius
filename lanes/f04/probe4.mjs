// Confirms the vectors of the lazy, catch-callback and default-callback tests (zod 4.6.5).
import { z } from "zod";

const tree = z.object({ name: z.string(), children: z.array(z.lazy(() => tree)).optional() });
const show = (schema, input) => {
  const r = schema.safeParse(input);
  console.log(JSON.stringify(input), r.success ? `ok:${JSON.stringify(r.data)}` : `err:${JSON.stringify(r.error.issues)}`);
};
show(tree, { name: "a", children: [{ name: "b" }, { name: "c", children: [] }] });
show(tree, { name: "a", children: [{ name: 1 }] });
show(z.string().catch((ctx) => ctx.error.issues.length), 5);
show(z.string().catch((ctx) => ctx.error.issues.length), "s");
show(z.object({ a: z.string().default(() => "made") }), {});
