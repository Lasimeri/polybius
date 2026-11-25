import { CONTRACTS } from "./workspace.ts";

const { permissionFullAccessReceiptSchema } = await import(
  `${CONTRACTS}/interfaces/permission-full-access.ts`
);

const receipt = () => ({
  interactionId: "i1",
  event: {
    id: "e1",
    sessionId: "sess_1",
    traceId: "t1",
    type: "session_mode_changed",
    timestamp: "2026-05-11T00:00:00.000Z",
    sequenceNumber: 4,
    payload: {
      mode: "yolo",
      planEnabled: false,
      previousMode: "guarded",
      previousPlanEnabled: false,
      source: "command",
      permissionGrant: { interactionId: "i1", queueItemIds: ["q1", "q2"] },
    },
  },
});

function show(label: string, value: unknown) {
  const result = permissionFullAccessReceiptSchema.safeParse(value);
  if (result.success) {
    const data = result.data as { event: { timestamp: unknown } };
    console.log(label, "ok", JSON.stringify(data), data.event.timestamp instanceof Date);
  } else {
    console.log(label, "fail", JSON.stringify(result.error.issues));
  }
}

show("valid", receipt());
const numeric = receipt();
(numeric.event as { timestamp: unknown }).timestamp = 1778457600000;
show("numeric-timestamp", numeric);
const mismatch = receipt();
mismatch.event.payload.permissionGrant.interactionId = "i2";
show("mismatch", mismatch);
const extra = receipt();
(extra.event.payload as Record<string, unknown>).extra = 1;
show("extra-key", extra);
const wrongMode = receipt();
(wrongMode.event.payload as Record<string, unknown>).mode = "build";
show("wrong-mode", wrongMode);
const emptyQueue = receipt();
emptyQueue.event.payload.permissionGrant.queueItemIds = [""];
show("empty-queue-id", emptyQueue);
const badDate = receipt();
(badDate.event as { timestamp: unknown }).timestamp = "nope";
show("bad-date", badDate);
