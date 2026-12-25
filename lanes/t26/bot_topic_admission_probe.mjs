// Rows of the original for zcode-agent/botTopicAdmission.ts.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/bot_topic_admission_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/bot_topic_admission_probe.mjs record
//
// Each row is a script on one admission. A step is `run` (a name, a key, a version), `invalidate`
// (a name, a key), `end` or `fail` (the name of a run whose send stands), `capture` (a key). Beside
// each step stand the events that came of it, sorted: the order inside one step is node's own.
import { existsSync, writeFileSync } from "node:fs";
import { setImmediate } from "node:timers/promises";
import { fileURLToPath } from "node:url";

await import("../t23/node_ts_hooks.mjs");
const out = fileURLToPath(new URL("./bot_topic_admission_probe.out", import.meta.url));
const taken = existsSync(out);
const { createBotTopicAdmission } = await import("/path/to/polybius-dev/ref/ZCodium-build/packages/services/src/zcode-agent/botTopicAdmission.ts");
const rows = [{ kind: "meta", node: process.version }];

const script = async (name, steps) => {
  const admission = createBotTopicAdmission();
  const sends = new Map();
  let events = [];
  const answers = [];
  for (const step of steps) {
    const [what, first, key, version] = step;
    if (what === "run") {
      const send = () => new Promise((resolve, reject) => {
        events.push(`sent ${first}`);
        sends.set(first, { resolve, reject });
      });
      admission.run(key, version, send).then((value) => events.push(`done ${value}`), (error) => events.push(`failed ${first}: ${error.message}`));
    } else if (what === "invalidate") {
      admission.invalidate(key).then(() => events.push(`invalidated ${first}`));
    } else if (what === "end") {
      sends.get(first).resolve(first);
    } else if (what === "fail") {
      sends.get(first).reject(new Error("refused"));
    } else {
      events.push(`version ${admission.capture(first)}`);
    }
    for (let turn = 0; turn < 3; turn += 1) await setImmediate();
    answers.push({ step, events: events.sort() });
    events = [];
  }
  rows.push({ kind: "script", name, answers });
};
await script("one-send", [["capture", "k"], ["run", "a", "k", 0], ["end", "a"], ["capture", "k"]]);
await script("in-line", [["run", "a", "k", 0], ["run", "b", "k", 0], ["run", "c", "k", 0], ["end", "a"], ["end", "b"], ["end", "c"]]);
await script("invalidated-while-one-is-sent", [["run", "a", "k", 0], ["run", "b", "k", 0], ["invalidate", "i", "k"], ["end", "a"], ["capture", "k"], ["run", "c", "k", 1], ["end", "c"]]);
await script("failed-send", [["run", "a", "k", 0], ["run", "b", "k", 0], ["fail", "a"], ["end", "b"], ["run", "c", "k", 0], ["end", "c"]]);
await script("other-key", [["run", "a", "k", 0], ["run", "b", "l", 0], ["invalidate", "i", "k"], ["capture", "l"], ["end", "b"], ["run", "c", "l", 0], ["end", "c"], ["end", "a"]]);
await script("invalidated-idle", [["invalidate", "i", "k"], ["capture", "k"], ["run", "a", "k", 0], ["run", "b", "k", 1], ["end", "b"]]);
await script("invalidated-twice", [["run", "a", "k", 0], ["invalidate", "i", "k"], ["invalidate", "j", "k"], ["capture", "k"], ["end", "a"], ["run", "b", "k", 1], ["run", "c", "k", 2], ["end", "c"]]);
await script("a-new-run-behind-an-invalidation", [["run", "a", "k", 0], ["invalidate", "i", "k"], ["run", "b", "k", 1], ["end", "a"], ["end", "b"]]);
await script("all-in-line-fall", [["run", "a", "k", 0], ["run", "b", "k", 0], ["run", "c", "k", 0], ["run", "d", "k", 1], ["invalidate", "i", "k"], ["fail", "a"], ["end", "d"]]);
await script("invalidated-by-version-ahead", [["run", "a", "k", 1], ["capture", "k"], ["run", "b", "k", 0], ["end", "b"]]);
await script("keys", [["run", "a", "", 0], ["run", "b", "__proto__", 0], ["invalidate", "i", ""], ["end", "b"], ["end", "a"], ["capture", ""], ["capture", "__proto__"]]);

const lines = rows.map((row) => JSON.stringify(row));
const leaks = lines.filter((line) => /1TB|\/home\b|\/media\/|[\u007f-\uffff]/.test(line)).length;
const summary = `rows ${rows.length}, steps ${rows.flatMap(({ answers }) => answers ?? []).length}, leaks ${leaks}`;
if (process.argv[2] === "small") {
  console.log(lines[3]);
  console.log(summary);
} else if (process.argv[2] === "record") {
  if (taken || leaks > 0) {
    console.log(`not written: exists ${taken}, leaks ${leaks}`);
    process.exitCode = 1;
  } else {
    writeFileSync(out, `${lines.join("\n")}\n`);
    console.log(summary);
  }
}
