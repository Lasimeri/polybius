// Probe (lane t5, twenty-first run): runtime/permission-full-access.ts, the two refusals before
// any store call: a store without commitPermissionFullAccess, and a busy queue.
import { grantPermissionFullAccess } from "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/src/runtime/permission-full-access.ts";

async function attempt(label: string, runtime: unknown) {
  try {
    const result = await grantPermissionFullAccess.call(runtime as never, "i-1");
    console.log(label, "ok", JSON.stringify(result));
  } catch (error) {
    console.log(label, "error", JSON.stringify((error as Error).message));
  }
}

await attempt("no_store", { sessionId: "s-own", pendingInputReservations: new Map() });
await attempt("store_without_method", { sessionId: "s-own", sessionStore: {}, pendingInputReservations: new Map() });
const store = { commitPermissionFullAccess: async () => {} };
await attempt("pending", { sessionId: "s-own", sessionStore: store, permissionFullAccessPending: true, pendingInputReservations: new Map() });
await attempt("reservation", { sessionId: "s-own", sessionStore: store, pendingInputReservations: new Map([["a", "b"]]) });
await attempt("drains", { sessionId: "s-own", sessionStore: store, pendingInputReservations: new Map(), pendingInputDrains: 2 });
