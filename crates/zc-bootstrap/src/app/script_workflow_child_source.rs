//! Port of `apps/zcode-cli/packages/bootstrap/src/app/script-workflow-child-source.ts` (194 lines):
//! the JavaScript text that the child of a script workflow runs. The file holds no logic of the
//! host: its one constant is data, and the workflow engine stays JavaScript.
//!
//! RECORDED DEVIATION, by the coordinator's ruling, which the owner may overturn: THE PAYLOAD IS THE
//! FIRST LINE THAT THE HOST WRITES TO THE CHILD'S STANDARD INPUT. In the original it is the last
//! argument of the child's command line. The reasons:
//! - a command line can be read by other programs of the machine, and the payload holds the user's
//!   script and its arguments;
//! - one argument is limited to 131,072 bytes with its closing zero, so a payload of 98,304 bytes
//!   of JSON or more could not be started (arithmetic; read, not run).
//!
//! The line is the same base64url text as the original's argument. The encoding stays because
//! node's line reader ends a line at U+2028 and U+2029 too, which JSON leaves raw.
//! TWO PLACES of the text change, and nothing else:
//! - its line 7, `const payload = ...nodeProcess.argv.at(-1)...`, is out;
//! - directly behind the line that makes `reader` stands the line that awaits the payload.
//!
//! WHAT THE TEXT ASKS OF THE HOST, one JSON object a line.
//! It writes to standard output:
//! - `{id, kind: "request", payload, type}`, `id` being "req_" and a count from 1. Type "agent" has
//!   the payload `{callPath, opts, phase, prompt}`, without `opts` and `phase` where they are
//!   undefined; type "workflow" has `{args, nameOrRef}`;
//! - `{kind: "event", type, payload}`: type "log" with `{message, phase}`, without `phase` before
//!   the first one; type "phase" with `{title}`;
//! - `{kind: "complete", ok: true, value}`, without `value` where it is undefined, or
//!   `{error, kind: "complete", ok: false, stack}`, without `stack` where no `Error` was thrown.
//!
//! It reads from standard input, behind the payload: `{kind: "response", id, ok, value, error}`. A
//! blank line, another kind and an unknown id are passed over; a line that is no JSON is named on
//! the error stream. An answer that holds U+2028 or U+2029 raw is cut in two there, and its request
//! is never answered (rows): the host has to escape both.
//! Of the payload it reads `args`, `budgetTotal` and `scriptBody`. It never reads the script's
//! address, which the original's host sends all the same, and the port's host with it.
//!
//! Rows: lanes/t23/script_workflow_child_source_probe.out. Both texts ran there on 32 invented
//! scripts inside the probe's own process, with doubles for `process` and its streams, and wrote
//! the same lines. That was node; 24.14.0 is not measured. READ, NOT RUN, and to be looked at by a
//! first live run: the awaiting line under bun, which is the port's engine, and a standard input
//! that ends before its first line.
//!
//! Nothing calls this file yet: its caller is `script_workflow_process.rs`.

/// The text of the child, a module: it imports, and it awaits at its top level.
pub const SCRIPT_WORKFLOW_CHILD_SOURCE: &str = r#"
import { AsyncLocalStorage } from "node:async_hooks";
import { createInterface } from "node:readline";
import { Console } from "node:console";

const nodeProcess = process;
const stderrConsole = new Console({ stdout: nodeProcess.stderr, stderr: nodeProcess.stderr });
globalThis.console = stderrConsole;

let nextRequestId = 0;
let currentPhase;
let spentTokens = 0;
const pending = new Map();
const contextStore = new AsyncLocalStorage();
const rootContext = { nextAgent: 0, nextBlock: 0, path: "root" };

const reader = createInterface({ input: nodeProcess.stdin });
const payload = JSON.parse(Buffer.from(await new Promise((resolve) => reader.once("line", resolve)), "base64url").toString("utf8"));
reader.on("line", (line) => {
  if (!line.trim()) return;
  let message;
  try {
    message = JSON.parse(line);
  } catch (error) {
    stderrConsole.error("Invalid workflow runner response", error);
    return;
  }
  if (message.kind !== "response") return;
  const waiter = pending.get(message.id);
  if (!waiter) return;
  pending.delete(message.id);
  if (message.ok) waiter.resolve(message.value);
  else waiter.reject(new Error(message.error || "Workflow runner request failed"));
});

function send(message) {
  nodeProcess.stdout.write(JSON.stringify(message) + "\n");
}

function notify(type, payloadValue) {
  send({ kind: "event", type, payload: payloadValue });
}

function callParent(type, payloadValue) {
  const id = "req_" + ++nextRequestId;
  send({ id, kind: "request", payload: payloadValue, type });
  return new Promise((resolve, reject) => {
    pending.set(id, { reject, resolve });
  });
}

function currentContext() {
  return contextStore.getStore() || rootContext;
}

function childContext(parent, label) {
  return { nextAgent: 0, nextBlock: 0, path: parent.path + "/" + label };
}

function nextBlockLabel(kind) {
  const context = currentContext();
  const index = context.nextBlock++;
  return kind + index;
}

globalThis.agent = async function agent(prompt, opts) {
  const context = currentContext();
  const callPath = context.path + "/agent" + context.nextAgent++;
  const result = await callParent("agent", {
    callPath,
    opts,
    phase: opts?.phase || currentPhase,
    prompt,
  });
  spentTokens += Number(result?.stats?.tokens?.total || 0);
  return result?.value;
};

globalThis.parallel = async function parallel(thunks) {
  if (!Array.isArray(thunks)) throw new Error("parallel() expects an array of thunks");
  const parent = currentContext();
  const block = nextBlockLabel("parallel");
  return Promise.all(
    thunks.map((thunk, index) =>
      contextStore
        .run(childContext(parent, block + "/item" + index), async () => thunk())
        .catch(() => null),
    ),
  );
};

globalThis.pipeline = async function pipeline(items, ...stages) {
  if (!Array.isArray(items)) throw new Error("pipeline() expects an array of items");
  const parent = currentContext();
  const block = nextBlockLabel("pipeline");
  return Promise.all(
    items.map((item, index) =>
      contextStore
        .run(childContext(parent, block + "/item" + index), async () => {
          let previous = item;
          for (let stageIndex = 0; stageIndex < stages.length; stageIndex += 1) {
            const stage = stages[stageIndex];
            previous = await contextStore.run(
              childContext(currentContext(), "stage" + stageIndex),
              async () => stage(previous, item, index),
            );
          }
          return previous;
        })
        .catch(() => null),
    ),
  );
};

globalThis.log = function log(message) {
  notify("log", { message: String(message), phase: currentPhase });
};

globalThis.phase = function phase(title) {
  currentPhase = String(title);
  notify("phase", { title: currentPhase });
};

globalThis.workflow = async function workflow(nameOrRef, args) {
  return callParent("workflow", { args, nameOrRef });
};

globalThis.args = payload.args;
globalThis.budget = {
  total: payload.budgetTotal ?? null,
  spent() {
    return spentTokens;
  },
  remaining() {
    if (payload.budgetTotal === undefined || payload.budgetTotal === null) return Infinity;
    return Math.max(0, payload.budgetTotal - spentTokens);
  },
};

const NativeDate = Date;
class WorkflowDate extends NativeDate {
  constructor(...args) {
    if (args.length === 0) throw new Error("argless new Date() is disabled in workflows");
    super(...args);
  }
  static now() {
    throw new Error("Date.now() is disabled in workflows");
  }
  static parse(value) {
    return NativeDate.parse(value);
  }
  static UTC(...args) {
    return NativeDate.UTC(...args);
  }
}
globalThis.Date = WorkflowDate;
Math.random = function random() {
  throw new Error("Math.random() is disabled in workflows");
};

Object.defineProperty(globalThis, "process", {
  configurable: false,
  value: undefined,
  writable: false,
});

try {
  const AsyncFunction = Object.getPrototypeOf(async function () {}).constructor;
  const run = new AsyncFunction(
    "agent",
    "parallel",
    "pipeline",
    "phase",
    "log",
    "args",
    "budget",
    "workflow",
    payload.scriptBody,
  );
  const value = await contextStore.run(rootContext, async () =>
    run(agent, parallel, pipeline, phase, log, args, budget, workflow),
  );
  send({ kind: "complete", ok: true, value });
  reader.close();
} catch (error) {
  send({
    error: error instanceof Error ? error.message : String(error),
    kind: "complete",
    ok: false,
    stack: error instanceof Error ? error.stack : undefined,
  });
  reader.close();
}
"#;

#[cfg(test)]
mod tests {
    use super::SCRIPT_WORKFLOW_CHILD_SOURCE;
    use serde_json::Value;
    use zc_adapters::plugins::zip_source::sha256_hex;

    /// The original's line 7, which is out.
    const ON_COMMAND_LINE: &str = "const payload = JSON.parse(Buffer.from(nodeProcess.argv.at(-1), \
        \"base64url\").toString(\"utf8\"));\n";
    /// The line in front of it in the original.
    const BEFORE_IT: &str = "const nodeProcess = process;\n";
    /// The port's line, and the original's line in front of it.
    const ON_STANDARD_INPUT: &str = "const payload = JSON.parse(Buffer.from(await new \
        Promise((resolve) => reader.once(\"line\", resolve)), \
        \"base64url\").toString(\"utf8\"));\n";
    const READER: &str = "const reader = createInterface({ input: nodeProcess.stdin });\n";

    /// `text` with its one `from` as `to`; none where `from` does not stand there exactly once.
    fn once(text: &str, from: &str, to: &str) -> Option<String> {
        (text.matches(from).count() == 1).then(|| text.replacen(from, to, 1))
    }

    /// What differs between a text and its row.
    fn differences(way: &str, text: &str, rows: &[Value]) -> Vec<String> {
        let row = rows
            .iter()
            .find(|row| row["type"] == "text" && row["way"] == way)
            .expect("each text has its row");
        let measured = [
            ("utf16", Value::from(text.encode_utf16().count())),
            ("bytes", Value::from(text.len())),
            ("sha256", Value::from(sha256_hex(text.as_bytes()))),
        ];
        measured
            .into_iter()
            .filter(|(member, value)| row[member] != *value)
            .map(|(member, _)| format!("{way}: {member}"))
            .collect()
    }

    /// The text without its two changes has the original's length and hash, so it IS the original's;
    /// the two changes applied to that give exactly the constant.
    #[test]
    fn the_text_is_the_originals_but_for_its_two_changes() {
        let rows: Vec<Value> =
            include_str!("../../../../lanes/t23/script_workflow_child_source_probe.out")
                .lines()
                .map(|line| serde_json::from_str(line).expect("a row is JSON"))
                .collect();
        let awaited = format!("{READER}{ON_STANDARD_INPUT}");
        let argument = format!("{BEFORE_IT}{ON_COMMAND_LINE}");

        let original = once(SCRIPT_WORKFLOW_CHILD_SOURCE, &awaited, READER)
            .and_then(|text| once(&text, BEFORE_IT, &argument))
            .expect("the port's line stands once, behind the reader");
        let port = once(&original, ON_COMMAND_LINE, "")
            .and_then(|text| once(&text, READER, &awaited))
            .expect("the original's line stands once");

        let mut failures = differences("original", &original, &rows);
        failures.extend(differences("port", SCRIPT_WORKFLOW_CHILD_SOURCE, &rows));
        if port != SCRIPT_WORKFLOW_CHILD_SOURCE {
            failures.push("the two changes do not give the constant".to_owned());
        }
        assert!(failures.is_empty(), "{failures:?}");
    }
}
