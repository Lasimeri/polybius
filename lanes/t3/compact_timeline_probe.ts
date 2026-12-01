// Prints what the original's app-compact-timeline.ts answers for the cases pinned in
// crates/zc-tui/src/app_compact_timeline.rs. Run: ./x js lanes/t3/compact_timeline_probe.ts
import {
  compactCommandFromText,
  compactErrorMessage,
  compactTimelineMessageFromPayload,
  createLocalCompactTimelineMessage,
  failLatestStartedCompactTimeline,
  isCompactSlashCommand,
  latestRetryableCompactCommand,
  upsertCompactTimelineMessage,
} from "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/tui/src/app-compact-timeline.ts";

const out = (name: string, value: unknown) =>
  console.log(`${name}\t${value === undefined ? "undefined" : JSON.stringify(value)}`);

for (const text of [
  "/compact",
  "  /compact  ",
  "/COMPACT",
  "/compress keep it short",
  "/compact\tfoo",
  "/compactx",
  "/compact   ",
  "hello",
  "/compact a\nb  ",
  "/Compress",
  "/compact" + String.fromCodePoint(0xa0) + "x",
]) {
  out(`cmd ${JSON.stringify(text)}`, compactCommandFromText(text));
  out(`is ${JSON.stringify(text)}`, isCompactSlashCommand(text));
}

const started = createLocalCompactTimelineMessage({ command: "/compact keep", status: "started" });
out("local.1", started);
const second = createLocalCompactTimelineMessage({ reason: "r", status: "failed" });
out("local.2", second);

for (const [name, payload] of [
  ["full", { operationId: "op1", status: "completed", attempt: 2, maxAttempts: 3, messageId: "m1", reason: "why", trigger: "auto" }],
  ["timelineStatus", { operationId: "op2", timelineStatus: "failed" }],
  ["status wins", { operationId: "op3", status: "retrying", timelineStatus: "failed" }],
  ["no op", { status: "started" }],
  ["empty op", { operationId: "", status: "started" }],
  ["bad status", { operationId: "x", status: "bogus" }],
  ["string attempt", { operationId: "x", status: "started", attempt: "2", messageId: "" }],
  ["null status", { operationId: "x", status: null, timelineStatus: "skipped" }],
] as const) {
  out(`payload ${name}`, compactTimelineMessageFromPayload(payload as Record<string, unknown>));
}

const user = { content: "hi", role: "user" };
const remote = compactTimelineMessageFromPayload({ operationId: "op-remote", status: "completed", trigger: "manual" })!;
out("upsert.replaces.local", upsertCompactTimelineMessage([user, started], remote));
const doneLocal = { ...started, timeline: { ...started.timeline!, status: "completed" } };
out("upsert.appends", upsertCompactTimelineMessage([user, doneLocal], remote));
const sameOp = compactTimelineMessageFromPayload({ operationId: "op-remote", status: "failed", reason: "boom" })!;
out("upsert.same.op", upsertCompactTimelineMessage([remote, user], sameOp));
const byMessage = compactTimelineMessageFromPayload({ operationId: "other", status: "completed", messageId: "msg-9" })!;
const withMessage = compactTimelineMessageFromPayload({ operationId: "first", status: "started", messageId: "msg-9" })!;
out("upsert.message.id", upsertCompactTimelineMessage([withMessage], byMessage));
out("upsert.no.op", upsertCompactTimelineMessage([user], { content: "", role: "timeline" } as never));

const failedCmd = { ...started, timeline: { ...started.timeline!, status: "failed" } };
const failedNoCmd = compactTimelineMessageFromPayload({ operationId: "f", status: "interrupted" })!;
out("retry.failed", latestRetryableCompactCommand([failedCmd, remote]));
out("retry.interrupted.no.command", latestRetryableCompactCommand([failedCmd, failedNoCmd]));
out("retry.none", latestRetryableCompactCommand([user, remote]));

out("fail.started", failLatestStartedCompactTimeline([user, started, user], "it broke"));
out("fail.none", failLatestStartedCompactTimeline([user, remote], "it broke"));

for (const [name, payload] of [
  ["nested", { error: { message: "x" }, message: "y" }],
  ["flat", { message: "y" }],
  ["empty nested", { error: { message: "" }, message: "z" }],
  ["none", {}],
  ["string", "str"],
  ["null", null],
  ["number message", { message: 5 }],
] as const) {
  out(`error ${name}`, compactErrorMessage(payload));
}
