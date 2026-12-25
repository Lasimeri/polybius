// What the turn-end screenshot of the original shows: the compiled `appendBrowserTurnScreenshot`
// (core runtime/methods/browser-turn-screenshot.ts) with a browser port, a runtime and a turn state
// that are doubles. Pure: it opens no browser and writes nothing but its record.
//
// Run:    HOME=$PWD/lanes/t23/scratch/home /usr/bin/node lanes/t23/browser_turn_screenshot_probe.mjs
//         (the fields of every case on the terminal, no record)
// Record: the same line with the argument `record`; writes browser_turn_screenshot_probe.out.
//
// node 26.15.0; 24.14.0, which the original pins, is not measured. A row: `image` as the browser
// port answered it, `display` as it stands in the persisted part (null: no part), `sameInResult`
// whether the result event carries an equal display, `events` the kinds in order, `warned` the
// events of the warnings. A base64 text of more than 100 units stands as `<first unit>*<length>`.
import { writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

await import("./node_ts_hooks.mjs");
const core = new URL(
  "../../../ref/ZCodium-build/apps/zcode-cli/packages/core/dist/",
  import.meta.url,
);
const { recordBrowserTurnPageActivity } = await import(new URL("repl/browser-turn-state.js", core));
const { appendBrowserTurnScreenshot } = await import(
  new URL("runtime/methods/browser-turn-screenshot.js", core)
);

const BUDGET = 200 * 1024;
const CASES = {
  "a-small-png": { base64: "UE5HLWJ5dGVz", mimeType: "image/png" },
  "a-small-jpeg": { base64: "SlBFRy1ieXRlcw==", mimeType: "image/jpeg" },
  "a-data-address": { base64: "data:image/png;base64,UE5HLWJ5dGVz", mimeType: "image/png" },
  "at-the-budget": { base64: "A".repeat(BUDGET), mimeType: "image/png" },
  "over-the-budget": { base64: "A".repeat(BUDGET + 4), mimeType: "image/png" },
  empty: { base64: "", mimeType: "image/png" },
  "no-image-type": { base64: "UE5HLWJ5dGVz", mimeType: "text/plain" },
};

const short = (key, value) =>
  key === "base64" && value.length > 100 ? `${value[0]}*${value.length}` : value;

async function play(name, image) {
  const sessionId = "session-shot";
  const turnId = `turn-${name}`;
  recordBrowserTurnPageActivity({
    meta: {
      browserUse: true,
      backendType: "iab",
      browserId: "iab-1",
      browserGeneration: 2,
      openTabIds: ["tab-1"],
      tabId: "tab-1",
      currentUrl: "http://127.0.0.1/",
    },
    sessionId,
    turnId,
  });
  const parts = [];
  const warned = [];
  const events = [];
  const runtime = {
    appendEvent: async () => undefined,
    browserControlPort: {
      execute: async ({ command }) =>
        command.method === "list"
          ? { ok: true, tabs: [{ tabId: "tab-1", active: true }] }
          : { ok: true, image },
    },
    createEvent: (type, payload) => ({ type, payload }),
    logger: { debug: () => undefined, warn: (_text, context) => warned.push(context.event) },
    persistPart: async (part) => void parts.push(part),
    sessionId,
  };
  const turnTraceContext = { traceId: "trace-1", turnId };
  const turnAbortSignal = new AbortController().signal;
  await appendBrowserTurnScreenshot(
    runtime,
    { events, turnAbortSignal, turnId, turnTraceContext },
    "message-1",
  );
  const display = parts[0]?.state.metadata.display ?? null;
  const shown = events.at(-1)?.payload.result.display ?? null;
  return {
    type: "screenshot",
    name,
    image,
    display,
    sameInResult: JSON.stringify(display) === JSON.stringify(shown),
    events: events.map((event) => event.type),
    warned,
  };
}

const rows = [];
for (const [name, image] of Object.entries(CASES)) rows.push(await play(name, image));
if (process.argv[2] === "record") {
  const meta = { type: "meta", node: process.versions.node, notMeasured: "24.14.0" };
  writeFileSync(
    fileURLToPath(new URL("./browser_turn_screenshot_probe.out", import.meta.url)),
    `${[meta, ...rows].map((row) => JSON.stringify(row, short)).join("\n")}\n`,
  );
  console.log(`rows ${rows.length}`);
} else {
  for (const row of rows)
    console.log(row.name, "display", JSON.stringify(row.display, short), "warned", row.warned.join());
}
