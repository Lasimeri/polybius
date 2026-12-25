//! Port of `apps/zcode-cli/packages/core/src/repl/executors.ts` (95 lines).
//!
//! The model's code runs in a `bun` child, one for each call; this file is the host's side of it. What the
//! original does with a context and a promise goes over three pipes here, one JSON line a frame:
//! - `start`, `settle` (what a `begin` came to) go in by the child's standard input;
//! - `answer` (what an `ask` came to) goes in by a pipe of its own, on which the child waits;
//! - `ask`, `begin`, `hand`, `result`, `done` come out by the third.
//!
//! WHERE THE LINES OF THE ORIGINAL STAND: 41 to 43 the signal before anything starts; 54 the wrapping; 59 to
//! 61 the budget (the child runs the code under it, [`sync_budget`] makes the number); 67 to 73
//! [`abort_reason`]; 75 to 95 the race with the signal, where one mailbox decides who was first.
//!
//! WHOLE, but for two things that wait: the code is not instrumented (lines 45 to 50) until `instrument.rs`
//! is ported; and no frame of kind `call` is sent, for no object of the program calls a function of the code
//! before step 6, so every `result` is out of order.
//!
//! THE CHILD'S TEXT [`NODE_REPL_CHILD`] is proven by its record (lanes/t18/node_repl_child_probe.out), taken
//! under `bun` 1.4.2 against a scripted host, with the original's own `instrument.ts` in the place of the
//! missing file. The tests compare it with the records of the original under node 26.15.0 (24.14.0, which the
//! original pins, is not measured): 245 rows are the same, 43 part, and `PARTED` in the tests names them by
//! their causes. A changed text fails a test until its record is taken again.
//!
//! READ, NOT PROBED in the original: that a merge without a surface leaves the code's own surface live
//! ([`ReplAnswer::surface`]); every merge of the browser's bridge has one, so no record of it could be taken.
//!
//! THE CHILD'S ENVIRONMENT is the host's, from the same list that the facade of `process` shows, but for
//! three names. The two of the pipes are added. `BUN_OPTIONS` is taken out: the engine would obey it before
//! the child's first act, a preload in it too, and no switch stops that. Its value travels in `start`, and the
//! child puts it back.
//!
//! WHAT IS THE PORT'S OWN, for the original's worker has no process and no stream of its own:
//! - The child's standard output and standard error are read and shown to nobody. The last 4096 bytes of
//!   the error stream join the text of [`ReplFault::Exited`] and nothing else, and only when the child left
//!   by a signal or with another status than 0. The line that the engine writes at every start because of
//!   `--tsconfig-override` is dropped from them.
//! - A frame that is malformed, unknown or out of order ends the call ([`ReplFrameError`]).
//! - A big integer or a value that contains itself, in a meta or in a result, ends the call with a text of the
//!   port ([`Unsendable`]). The original never answers such a call, and its host writes nothing
//!   (lanes/t18/node_repl_no_answer_probe.out).
//! - After `done` and after a wrong frame the exit is waited for, 2 s at most; after an exit without `done` the
//!   pipe is read for 1 s at most.
//! - What the code started dies with the call, plain or detached. In the original it lives on, 4 of 4 rows,
//!   after an end by the limit and by a value (lanes/t18/node_repl_started_probe.out).
//!
//! OPEN, NOT BUILT: a child that loops after the host's end lives on; that needs the death signal.
//! A frame nested deeper than 128 levels is malformed, for the parser stops there.
//!
//! The wording of [`unhandled_rejection`] is that of node 26.15.0; 24.14.0, which the original pins, is not
//! measured.

use std::fmt;
use std::sync::Arc;

use serde_json::Value;
use zc_rt::child::ChildExit;
use zc_rt::{CancelReason, CancelToken};

use super::node_repl_runtime_helpers::RestrictedProcess;
use super::node_repl_session::{NodeReplImage, NodeReplRequestMeta, NodeReplRunError};
use crate::browser_client::playwright::JsValue;
use crate::browser_client::result::BrowserClientError;

/// The variable in which the child finds the number of the pipe that takes its frames.
pub const CHILD_WRITES_NAME: &str = "NODE_REPL_CHILD_WRITES";
/// The variable in which the child finds the number of the pipe that brings its answers.
pub const CHILD_READS_NAME: &str = "NODE_REPL_CHILD_READS";
/// The engine's own options, which it obeys before the child's first act.
pub const ENGINE_OPTIONS_NAME: &str = "BUN_OPTIONS";

/// The key of a global that the host injects.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReplKey {
    Name(String),
    /// The key of a `Symbol.for`.
    Symbol(String),
}

/// An object of the program that the code reaches as a global.
pub struct ReplObject {
    pub number: u32,
    pub key: ReplKey,
    pub class: String,
    /// The plain values, in their order.
    pub values: Vec<(String, JsValue)>,
    /// The members that answer at once: the code stands still meanwhile.
    pub asks: Vec<String>,
    /// The members that answer with a promise.
    pub begins: Vec<String>,
}

/// One run of the model's code.
pub struct ReplCall {
    pub code: String,
    pub request_meta: NodeReplRequestMeta,
    pub sync_timeout_ms: Option<f64>,
    pub process: RestrictedProcess,
    pub objects: Vec<ReplObject>,
}

/// What a member of an object came to.
pub struct ReplAnswer {
    pub value: JsValue,
    /// A bridge merged a meta: the child answers with [`HandedIn::Merged`] at the place in the order where
    /// the code takes the value.
    pub merged: bool,
    /// The merged meta holds a surface: the first level of the code's own surface is copied there.
    pub surface: bool,
    /// The parts of the value that the sink shares with the code; the child reads them again at the end.
    pub shared: Vec<String>,
}

/// What the code handed in, in its order. A number stands for a value that is read at the end.
#[derive(Debug, Clone, PartialEq)]
pub enum HandedIn {
    Log(String),
    Image(NodeReplImage),
    Meta(u64),
    Result(u64),
    /// The answer with this id, whose bridge merged a meta, reached the code.
    Merged(u64),
}

/// Who answers the code.
pub trait ReplCallHost: Send + Sync {
    /// The code stands still until this returns. `id` names the answer in [`HandedIn::Merged`] and in
    /// [`ReplDone::shared`].
    fn ask(
        &self,
        id: u64,
        object: u32,
        member: &str,
        args: Vec<JsValue>,
    ) -> Result<ReplAnswer, BrowserClientError>;

    /// The code goes on meanwhile; each of these calls has a thread of its own.
    fn begin(
        &self,
        id: u64,
        object: u32,
        member: &str,
        args: Vec<JsValue>,
    ) -> Result<ReplAnswer, BrowserClientError>;

    fn handed(&self, what: HandedIn);
}

/// The end of the code: its value or its error, and what the child read at the end.
#[derive(Debug, Clone, PartialEq)]
pub struct ReplDone {
    /// The value as text, none for undefined.
    pub outcome: Result<Option<String>, NodeReplRunError>,
    /// The metas and the structured results by their numbers.
    pub metas: Vec<(u64, Value)>,
    pub results: Vec<(u64, Value)>,
    /// The shared parts of an answer by its id, as an object.
    pub shared: Vec<(u64, Value)>,
}

/// A frame that the child's own text never sends. No text of these holds anything of the frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplFrameError {
    Malformed(&'static str),
    Unknown(&'static str),
    OutOfOrder(&'static str),
}

impl fmt::Display for ReplFrameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (kind, case) = match self {
            ReplFrameError::Malformed(case) => ("malformed", case),
            ReplFrameError::Unknown(case) => ("unknown", case),
            ReplFrameError::OutOfOrder(case) => ("out of order", case),
        };
        write!(f, "node_repl child sent a frame that is {kind}: {case}")
    }
}

/// A value that has no form on the way to the client.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unsendable {
    BigInteger,
    Cycle,
}

/// The call fails; no result of the code arrives.
#[derive(Debug, Clone, PartialEq)]
pub enum ReplFault {
    /// The signal came first.
    Aborted(NodeReplRunError),
    /// The child left without `done`; the end of what it wrote to its error stream.
    Exited {
        exit: ChildExit,
        stderr: String,
    },
    /// An error that nobody handled; no name where the code threw something that is no error.
    Uncaught {
        name: Option<String>,
        message: String,
    },
    Unsendable(Unsendable),
    Frame(ReplFrameError),
    NotStarted(String),
}

impl fmt::Display for ReplFault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ReplFault::Aborted(error) => f.write_str(&error.message),
            ReplFault::Exited { exit, stderr } => {
                f.write_str("node_repl worker exited before returning a result (")?;
                match (exit.status, exit.signal) {
                    (Some(status), _) => write!(f, "{status})")?,
                    (None, Some(signal)) => write!(f, "signal {signal})")?,
                    (None, None) => f.write_str("no status)")?,
                }
                match stderr.trim() {
                    "" => Ok(()),
                    _ if exit.status == Some(0) => Ok(()),
                    stderr => write!(f, "\n{stderr}"),
                }
            }
            ReplFault::Uncaught { message, .. } => f.write_str(message),
            ReplFault::Unsendable(what) => {
                let what = match what {
                    Unsendable::BigInteger => "a big integer has no JSON form",
                    Unsendable::Cycle => "a value contains itself",
                };
                write!(f, "node_repl could not send the call's values: {what}")
            }
            ReplFault::Frame(error) => error.fmt(f),
            ReplFault::NotStarted(why) => write!(f, "node_repl child did not start: {why}"),
        }
    }
}

impl std::error::Error for ReplFault {}

impl From<ReplFrameError> for ReplFault {
    fn from(error: ReplFrameError) -> ReplFault {
        ReplFault::Frame(error)
    }
}

/// Runs the code of one call. A `Result` of the code is in [`ReplDone::outcome`]; a [`ReplFault`] is the
/// end of the whole call.
pub trait ReplExecutor: Send + Sync {
    fn run(
        &self,
        call: ReplCall,
        host: Arc<dyn ReplCallHost>,
        cancel: &CancelToken,
    ) -> Result<ReplDone, ReplFault>;
}

/// Runs the code as the body of an async function in a child of its own.
pub struct IifeContextExecutor {
    /// The engine, and what it is started with.
    pub program: String,
    pub args: Vec<String>,
}

impl IifeContextExecutor {
    /// `program` is the engine, a `bun`.
    pub fn new(program: impl Into<String>) -> IifeContextExecutor {
        let args = ENGINE_SWITCHES.into_iter().chain(["-e", NODE_REPL_CHILD]);
        IifeContextExecutor {
            program: program.into(),
            args: args.map(str::to_string).collect(),
        }
    }
}

/// With these the engine loads nothing of the user's project by itself: no `.env`, no `bunfig.toml` with a
/// preload, no path names of `tsconfig.json`, no package from the network
/// (lanes/t18/bun_child_start_probe.out). The third makes it write one line to its error stream.
pub const ENGINE_SWITCHES: [&str; 4] = [
    "--no-env-file",
    "--config=/dev/null",
    "--tsconfig-override=/dev/null",
    "--no-install",
];

/// The child: one text, given by `-e`, which takes less than 131,072 bytes. It holds what holds a live value
/// of the code, written new for these parts of the original:
/// - `node-repl-session.ts` 144 to 233 the context, its globals, its timers and `require`; 183 to 189 and 236
///   to 244 the console's texts; 251 to 295 the bytes of an image; 297 to 320 the checks of a meta and of a
///   result, whose errors the code sees; 454 to 459 `importModule`;
/// - `node-repl-runtime-helpers.ts` 5 to 24 the facade's functions and its freezing; 26 to 40 `require` with
///   the facade; 42 to 72 the texts of a value and of an error;
/// - `executors.ts` 59 to 61 the run under the budget.
///
/// OURS ALONE: the pipes and the frames; the objects made of `start`; the two handlers for what nobody
/// handles; `plain`, which stands for the structured clone and the JSON on the original's way to its client.
/// THE TURNS: the code is heard for three turns of microtasks after its end, and the values are read after
/// five (lanes/t18/node_repl_end_probe.out and node_repl_late_change_probe.out).
///
/// NO SANDBOX, as the original says of its own: vm is no secure sandbox, and the isolation is the business
/// of the permissions above it. `Bun` is undefined by name, through `globalThis`, the facade and
/// `require("node:process")`, and `bun` and `bun:` names are refused as missing modules. These ways still
/// reach the engine's global: a function constructor of the child's own realm
/// (`setTimeout.constructor("return Bun")()`), `node:vm` in this context, `createRequire`. A process started
/// by the engine's own spawn gets the environment of the child's start: with the two names of the pipes and
/// without `BUN_OPTIONS`. Whether the pipes themselves reach it, and what a native module reaches, is NOT
/// MEASURED.
///
/// A MODULE THAT IS NOT THERE gets node's error, made of the engine's, which is no Error
/// (lanes/t18/node_repl_missing_module_probe.out and node_repl_missing_module_more_probe.out).
///
/// What differs besides: the path in the text of a missing `import` is the child's, a relative `import` starts
/// at the working directory and not at the host's file, the require stack of a module that is missing inside
/// another file names that file alone, and half of a surrogate pair leaves as U+FFFD. The engine words its
/// other errors (`new Array(-1)`, a syntax error that the parser lets through) and its stacks. Of the objects
/// that node refuses to clone, functions, symbols, proxies, promises and `URL` are known here.
pub const NODE_REPL_CHILD: &str = r##"
"use strict";
// The first act: nothing that the code starts shall find the pipes.
const [writes, reads] = ["NODE_REPL_CHILD_WRITES", "NODE_REPL_CHILD_READS"].map((name) => {
  const number = Number(process.env[name]);
  delete process.env[name];
  return number;
});
const { readSync, writeSync } = require("node:fs");
const { createRequire } = require("node:module");
const { homedir, tmpdir } = require("node:os");
const { dirname, resolve: resolvePath } = require("node:path");
const { pathToFileURL } = require("node:url");
const { inspect, types } = require("node:util");
const { createContext, runInContext } = require("node:vm");

const SURFACE = "zcode/toolSurface";
const isRecord = (it) => Boolean(it) && typeof it === "object" && !Array.isArray(it);

// ---- the frames ----

const encoder = new TextEncoder();
// Half a surrogate pair stands escaped in the JSON; no strict parser takes it.
const send = (frame) => {
  const json = JSON.stringify(frame).replace(/\\\\|\\ud[89a-f][0-9a-f]{2}/g, (it) => (it === "\\\\" ? it : "\\ufffd"));
  const bytes = encoder.encode(`${json}\n`);
  for (let at = 0; at < bytes.length; ) at += writeSync(writes, bytes, at);
};

let unread = Buffer.alloc(0);
const readAnswer = () => {
  for (;;) {
    const end = unread.indexOf(10);
    if (end >= 0) {
      const line = unread.toString("utf8", 0, end);
      unread = unread.subarray(end + 1);
      return JSON.parse(line);
    }
    const chunk = Buffer.allocUnsafe(65536);
    const count = readSync(reads, chunk, 0, chunk.length, null);
    if (count === 0) process.exit(0); // the host is gone
    unread = Buffer.concat([unread, chunk.subarray(0, count)]);
  }
};

const wrapped = (kind, value) => ({ $: kind, v: value });
const encode = (value, open = new Set()) => {
  if (value === undefined || typeof value === "symbol") return { $: "undefined" };
  if (typeof value === "function") return wrapped("function", String(value));
  if (typeof value === "bigint") throw new TypeError("Do not know how to serialize a BigInt");
  if (typeof value === "number") {
    if (Object.is(value, -0)) return wrapped("number", "-0");
    return Number.isFinite(value) ? value : wrapped("number", String(value));
  }
  if (typeof value !== "object" || value === null) return value;
  if (open.has(value)) throw new TypeError("Converting circular structure to JSON");
  open.add(value);
  let result;
  if (typeof value.toJSON === "function") result = encode(value.toJSON(), open);
  else if (types.isUint8Array(value)) result = wrapped("bytes", Buffer.from(value).toString("base64"));
  else if (types.isRegExp(value)) result = wrapped("regexp", { source: value.source, flags: value.flags });
  else if (Array.isArray(value)) result = Array.from(value, (one) => encode(one, open));
  else {
    result = Object.fromEntries(Object.entries(value).map(([name, one]) => [name, encode(one, open)]));
    if ("$" in result) result = wrapped("object", result);
  }
  open.delete(value);
  return result;
};
const decode = (value) => {
  if (Array.isArray(value)) return value.map(decode);
  if (!isRecord(value)) return value;
  const members = (it) => Object.fromEntries(Object.entries(it).map(([name, one]) => [name, decode(one)]));
  if (!("$" in value)) return members(value);
  switch (value.$) {
    case "number": return Number(value.v);
    case "bytes": return new Uint8Array(Buffer.from(value.v, "base64"));
    case "regexp": return new RegExp(value.v.source, value.v.flags);
    case "object": return members(value.v);
    default: return undefined; // and a function, which the host never gives
  }
};

// ---- what the code hands in ----

let hears = true;
const metas = [];
const results = [];
const shared = [];

// The first level of a meta is copied at the call; what lies below stays the code's own.
const setResponseMeta = (meta) => {
  if (!hears) return;
  if (!isRecord(meta)) throw new TypeError("nodeRepl.setResponseMeta requires a plain object");
  metas.push(Object.assign({}, meta));
  send({ kind: "hand", what: "meta", number: metas.length });
};
const emitStructuredResult = (result) => {
  if (!hears) return;
  if (!isRecord(result)) throw new TypeError("nodeRepl.emitStructuredResult requires a result object");
  if (!Array.isArray(result.content)) throw new TypeError("nodeRepl.emitStructuredResult requires a content array");
  for (const block of result.content) {
    if (!block || typeof block !== "object" || typeof block.type !== "string") {
      throw new TypeError("nodeRepl.emitStructuredResult content blocks require a type");
    }
  }
  results.push(result);
  send({ kind: "hand", what: "result", number: results.length });
};
const emitImage = (image) => {
  if (!hears) return;
  const isBytes = (ArrayBuffer.isView(image) && !(image instanceof DataView)) || Array.isArray(image);
  const { base64: given, bytes, dataUrl, mimeType } = isBytes ? { bytes: image } : (image ?? {});
  let base64 = null;
  let mimeTypeOfUrl;
  if (typeof dataUrl === "string") {
    const match = /^data:([^;,]+);base64,(.+)$/u.exec(dataUrl);
    if (match) [, mimeTypeOfUrl, base64] = match;
  } else if (typeof given === "string" && given.length > 0) {
    base64 = given;
  } else if (bytes != null) {
    try {
      base64 = Buffer.from(bytes).toString("base64");
    } catch {
      base64 = null;
    }
  }
  if (!base64) {
    throw new TypeError(
      "nodeRepl.emitImage requires bytes, dataUrl, { base64 }, or { bytes }; e.g. emitImage(await tab.screenshot())",
    );
  }
  const type = typeof mimeType === "string" && mimeType ? mimeType : (mimeTypeOfUrl ?? "image/png");
  send({ kind: "hand", what: "image", base64, mimeType: type });
};
const emit = (args) => {
  if (!hears) return;
  const text = args.map((one) => (typeof one === "string" ? one : (textOf(one) ?? "undefined"))).join(" ");
  send({ kind: "hand", what: "log", text });
};

// ---- texts ----

// `String(value)`; node's words where a value has no way to become one.
const asText = (value) => {
  if (isRecord(value) && typeof value.toString !== "function" && typeof value.valueOf !== "function") {
    throw new TypeError("Cannot convert object to primitive value");
  }
  return String(value);
};
const textOf = (value) => {
  if (value === undefined) return undefined;
  if (typeof value === "string") return value;
  if (ArrayBuffer.isView(value) && !(value instanceof DataView)) return inspect(value, { maxArrayLength: 100 });
  try {
    return JSON.stringify(value, null, 2) ?? asText(value);
  } catch {
    return asText(value);
  }
};
const fieldsOf = (error) => {
  if (!error || typeof error !== "object") return { name: "Error", message: String(error) };
  const { name, message, stack } = error;
  return {
    name: typeof name === "string" ? name : "Error",
    message: typeof message === "string" ? message : asText(error),
    stack: typeof stack === "string" ? stack : undefined,
  };
};
// As node writes a value into its sentence on a rejection.
const reasonOf = (value) => {
  if (Array.isArray(value)) return "[object Array]";
  if (value === null || typeof value !== "object") return String(value);
  return `#<${value.constructor?.name || "Object"}>`;
};

// ---- the end ----

// What a structured clone and then JSON make of a value: `undefined` stays for JSON to drop. A big integer
// and a cycle are noted, for a value that cannot be cloned comes before them.
let unsendable;
const plain = (value, open = new Set()) => {
  const refuse = (text) => Object.assign(new Error(text), { name: "DataCloneError" });
  if (typeof value === "function" || typeof value === "symbol") throw refuse(`${String(value)} could not be cloned.`);
  if (typeof value === "bigint") return void (unsendable ??= "bigint");
  if (typeof value !== "object" || value === null) return value;
  if (types.isProxy(value) || types.isPromise(value)) {
    throw refuse(`${types.isPromise(value) ? "[object Promise]" : Object.prototype.toString.call(value)} could not be cloned.`);
  }
  if (value instanceof URL) throw refuse("Cannot clone object of unsupported type.");
  if (types.isDate(value)) return Number.isNaN(value.getTime()) ? null : value.toISOString();
  if (types.isBoxedPrimitive(value)) return plain(value.valueOf(), open);
  if (types.isRegExp(value) || types.isNativeError(value)) return {};
  if (types.isAnyArrayBuffer(value) || types.isDataView(value)) return {};
  if (open.has(value)) return void (unsendable ??= "cycle");
  open.add(value);
  // What the clone takes and JSON leaves out: there only a value without a clone counts.
  const leftOut = (one) => {
    const noted = unsendable;
    plain(one, open);
    unsendable = noted;
  };
  let result;
  if (types.isMap(value) || types.isSet(value)) {
    result = {};
    for (const one of value) leftOut(one);
  } else if (Array.isArray(value)) {
    result = Array.from({ length: value.length }, (_, index) => plain(value[index], open));
    for (const name of Object.keys(value)) if (!Object.hasOwn(result, name)) leftOut(value[name]);
  } else {
    result = Object.create(null);
    for (const name of Object.keys(value)) result[name] = plain(value[name], open);
  }
  open.delete(value);
  return result;
};

let over = false;
const end = (frame) => {
  if (over) return;
  over = true;
  send({ kind: "done", ...frame });
};
const uncaught = (error, rejected) => {
  const isError = types.isNativeError(error) || error instanceof Error;
  end({
    uncaught: isError
      ? { isError, name: String(error.name), message: String(error.message) }
      : { isError, rejected, text: rejected ? reasonOf(error) : String(error) },
  });
};
const endWith = (outcome) => {
  try {
    const structured = results.map((result, index) => [index + 1, plain(result)]);
    // A key that a later meta sets again keeps its place, and its value here never leaves.
    const own = metas.map((meta, index) => {
      const later = metas.slice(index + 1);
      const kept = Object.keys(meta).map((name) => [name, later.some((one) => Object.hasOwn(one, name)) ? null : plain(meta[name])]);
      return [index + 1, Object.fromEntries(kept.filter(([, value]) => value !== undefined))];
    });
    const parts = shared.map(([id, value, names]) => {
      const part = (name) => name.split(".").reduce((it, one) => it?.[one], value);
      return [id, Object.fromEntries(names.map((name) => [name, plain(part(name))]))];
    });
    end(unsendable ? { unsendable } : { ...outcome, metas: own, results: structured, shared: parts });
  } catch (error) {
    uncaught(error, false);
  }
};
const afterTurns = (turns, act) => (turns === 0 ? act() : queueMicrotask(() => afterTurns(turns - 1, act)));

process.on("uncaughtException", (error) => uncaught(error, false));
process.on("unhandledRejection", (reason) => uncaught(reason, true));

// ---- the objects of the program ----

const pending = new Map();
let requests = 0;

/** The value of an answer, or its error thrown; a merge is told at this place in the order. */
const take = (answer) => {
  if (!answer.ok) {
    const { name, message } = answer.error;
    if (name === "TypeError") throw new TypeError(message);
    const error = new Error(message);
    if (name !== "Error") error.name = name;
    throw error;
  }
  const value = decode(answer.value);
  if (answer.shared.length > 0) shared.push([answer.id, value, answer.shared]);
  if (answer.merged) {
    // A merge with a surface spreads the code's own: its first level is the code's no longer.
    if (answer.surface) for (const meta of metas) if (isRecord(meta[SURFACE])) meta[SURFACE] = { ...meta[SURFACE] };
    send({ kind: "hand", what: "merged", id: answer.id });
  }
  return value;
};
const request = (kind, object, member, args) => {
  const encoded = args.map((one) => encode(one));
  requests += 1;
  send({ kind, id: requests, object, member, args: encoded });
  return requests;
};
const ask = (object, member, args) => {
  request("ask", object, member, args);
  return take(readAnswer());
};
const begin = async (object, member, args) => {
  const id = request("begin", object, member, args);
  // An open request holds the child, as the original's open socket holds its worker.
  if (pending.size === 0) process.stdin.ref();
  const answer = await new Promise((settle) => pending.set(id, settle));
  return take(answer);
};
const settle = (answer) => {
  const settled = pending.get(answer.id);
  pending.delete(answer.id);
  if (pending.size === 0) process.stdin.unref();
  settled?.(answer);
};
const made = ({ number, class: name, values, asks, begins }) => {
  const object = name === "Object" ? {} : new { [name]: class {} }[name]();
  for (const [member, value] of values) object[member] = decode(value);
  for (const member of asks) object[member] = (...args) => ask(number, member, args);
  for (const member of begins) object[member] = (...args) => begin(number, member, args);
  return object;
};

// ---- the context ----

const isProcess = (specifier) => specifier === "process" || specifier === "node:process";
const isEngine = (specifier) => typeof specifier === "string" && /^bun(?:$|[:/])/.test(specifier);

const facadeOf = ({ argv, env, execArgv, pid }) =>
  Object.freeze({
    arch: process.arch,
    argv: Object.freeze([...argv]),
    cwd: () => process.cwd(),
    env: Object.freeze(Object.fromEntries(env)),
    execArgv: Object.freeze([...execArgv]),
    execPath: process.execPath,
    hrtime: process.hrtime.bind(process),
    memoryUsage: process.memoryUsage.bind(process),
    nextTick: process.nextTick.bind(process),
    pid,
    platform: process.platform,
    release: Object.freeze({ ...process.release }),
    resourceUsage: process.resourceUsage.bind(process),
    uptime: process.uptime.bind(process),
    version: process.version,
    versions: Object.freeze({ ...process.versions }),
  });

// Node's error for a module that is not there; all codes but one stand in its text.
const missing = (message, fields) => {
  const error = Object.assign(new Error(message), fields);
  if (fields.code !== "MODULE_NOT_FOUND") {
    Object.defineProperty(error, "toString", { value: () => `Error [${fields.code}]: ${message}` });
  }
  return error;
};
// The engine's own has node's code and node's sentence, but is no Error; and where node names the whole path
// of a file that an `import` misses, it names what the code wrote.
const asNodes = (error) => {
  if (error?.constructor?.name !== "ResolveMessage") return error;
  const { code, message, referrer, requireStack, specifier } = error;
  if (code === "MODULE_NOT_FOUND") return missing(message, { code, requireStack: [...requireStack] });
  if (code !== "ERR_MODULE_NOT_FOUND" || !/^(?:\.{0,2}\/)/.test(specifier)) return missing(message, { code });
  const path = resolvePath(dirname(referrer), specifier);
  return missing(message.replace(`'${specifier}'`, () => `'${path}'`), { code, url: pathToFileURL(path).href });
};

const requireWith = (restricted) => {
  const base = createRequire(`${process.cwd()}/`);
  const checked = (specifier, act) => {
    if (isEngine(specifier)) {
      const from = `${process.cwd()}/noop.js`;
      const text = `Cannot find module '${specifier}'\nRequire stack:\n- ${from}`;
      throw missing(text, { code: "MODULE_NOT_FOUND", requireStack: [from] });
    }
    try {
      return act();
    } catch (error) {
      throw asNodes(error);
    }
  };
  const facade = (specifier) => (isProcess(specifier) ? restricted : checked(specifier, () => base(specifier)));
  const resolve = (specifier, options) => checked(specifier, () => base.resolve(specifier, options));
  resolve.paths = base.resolve.paths;
  facade.cache = base.cache;
  facade.extensions = base.extensions;
  facade.main = undefined; // the engine has one for `-e`, the original's worker has none
  facade.resolve = resolve;
  return facade;
};

const importWith = (restricted) => async (specifier) => {
  if (isProcess(specifier)) return { ...restricted, default: restricted };
  if (isEngine(specifier)) {
    const [code, text] = specifier.startsWith("bun:")
      ? ["ERR_UNSUPPORTED_ESM_URL_SCHEME", "Only URLs with a scheme in: file, data, and node are supported by the default ESM loader. Received protocol 'bun:'"]
      : ["ERR_MODULE_NOT_FOUND", `Cannot find package 'bun' imported from ${process.cwd()}/[eval]`];
    throw missing(text, { code });
  }
  try {
    return await import(specifier);
  } catch (error) {
    throw asNodes(error);
  }
};

const run = (start) => {
  if (start.engineOptions !== undefined) process.env.BUN_OPTIONS = start.engineOptions;
  const restricted = facadeOf(start.process);
  const nodeRepl = {
    cwd: process.cwd(),
    homeDir: homedir(),
    tmpDir: tmpdir(),
    requestMeta: { ...start.requestMeta },
    write: (text) => emit([text]),
    emitImage: (image) => emitImage(image),
    emitStructuredResult: (result) => emitStructuredResult(result),
    setResponseMeta: (meta) => setResponseMeta(meta),
  };
  const print = (...args) => emit(args);
  const sandbox = {
    console: {
      log: (...args) => print(...args),
      info: (...args) => print(...args),
      warn: (...args) => print(...args),
      error: (...args) => print(...args),
      debug: (...args) => print(...args),
    },
    process: restricted,
    Buffer,
    URL,
    URLSearchParams,
    TextEncoder,
    TextDecoder,
    setTimeout: (callback, delay, ...args) => setTimeout(() => void callback(...args), delay),
    clearTimeout: (handle) => clearTimeout(handle),
    setInterval: (callback, delay, ...args) => setInterval(callback, delay, ...args),
    clearInterval: (handle) => clearInterval(handle),
    queueMicrotask,
    structuredClone,
    require: requireWith(restricted),
    importModule: importWith(restricted),
    nodeRepl,
  };
  for (const object of start.objects) {
    const { name, symbol } = object.key;
    sandbox[symbol === undefined ? name : Symbol.for(symbol)] = made(object);
  }
  const context = createContext(sandbox);
  runInContext("globalThis.globalThis = globalThis;", context);

  // The code is heard for three turns after its end, this one included; the values are read two later.
  const ended = (read) =>
    afterTurns(2, () => {
      let last;
      try {
        const outcome = read();
        last = () => endWith(outcome);
      } catch (error) {
        last = () => uncaught(error, false);
      }
      hears = false;
      nodeRepl.requestMeta = {};
      afterTurns(2, last);
    });
  const failed = (error) => ended(() => ({ error: fieldsOf(error) }));
  // What making the text throws is an error of the code; what making the error's fields throws ends the run.
  const succeeded = (value) =>
    ended(() => {
      try {
        return { result: textOf(value) };
      } catch (error) {
        return { error: fieldsOf(error) };
      }
    });
  try {
    const promise = runInContext(start.code, context, { timeout: start.syncTimeoutMs });
    promise.then(succeeded, failed);
  } catch (error) {
    failed(error);
  }
};

// ---- standard input: `start`, then what settles later ----

let arrived = "";
let started = false;
process.stdin.setEncoding("utf8");
process.stdin.on("data", (chunk) => {
  let from = arrived.length;
  arrived += chunk;
  for (let at = arrived.indexOf("\n", from); at >= 0; at = arrived.indexOf("\n")) {
    const frame = JSON.parse(arrived.slice(0, at));
    arrived = arrived.slice(at + 1);
    if (started) {
      settle(frame);
    } else {
      started = true;
      // With nothing open the child leaves by itself.
      process.stdin.unref();
      run(frame);
    }
  }
});
process.stdin.on("end", () => process.exit(0)); // the host is gone
"##;

impl ReplExecutor for IifeContextExecutor {
    fn run(
        &self,
        call: ReplCall,
        host: Arc<dyn ReplCallHost>,
        cancel: &CancelToken,
    ) -> Result<ReplDone, ReplFault> {
        if let Some(reason) = cancel.reason() {
            return Err(ReplFault::Aborted(abort_reason(&reason)));
        }
        child::converse(&self.program, &self.args, call, host, cancel)
    }
}

/// The child, its pipes and its frames.
mod child {
    use std::collections::HashSet;
    use std::fs::File;
    use std::io::{BufRead, BufReader, Write};
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use serde_json::{Map, Value, json};
    use zc_json::number::canonical;
    use zc_libs::codec::base64_encode;
    use zc_rt::child::{
        ChildEvent, ChildExit, ChildSpec, PipeDirection, RunningChild, spawn_child,
    };
    use zc_rt::mailbox::{Mailbox, Sender, mailbox};
    use zc_rt::registry::spawn;
    use zc_rt::{CancelReason, CancelToken};

    use super::ReplFrameError::{Malformed, OutOfOrder, Unknown};
    use super::{
        CHILD_READS_NAME, CHILD_WRITES_NAME, ENGINE_OPTIONS_NAME, HandedIn, ReplAnswer, ReplCall,
        ReplCallHost, ReplDone, ReplFault, ReplFrameError, ReplKey, ReplObject, Unsendable,
        abort_reason, sync_budget, unhandled_rejection,
    };
    use crate::browser_client::playwright::JsValue;
    use crate::browser_client::result::{BrowserClientError, base64_to_bytes};
    use crate::repl::node_repl_session::{NodeReplImage, NodeReplRunError};

    /// How long the exit is waited for once the call has its end.
    const EXIT_LIMIT: Duration = Duration::from_secs(2);
    /// How long the pipe is read after an exit without `done`.
    const REST_LIMIT: Duration = Duration::from_secs(1);
    /// How much of the end of the error stream is kept, in bytes.
    const LAST_WORDS: usize = 4_096;
    /// How the line begins that `--tsconfig-override` makes the engine write at every start; it says
    /// nothing about the code (lanes/t18/bun_child_start_probe.out).
    const ENGINES_LINE: &[u8] = b"Internal error: directory mismatch for directory ";

    enum Event {
        /// One line of the pipe, without its end.
        Frame(Vec<u8>),
        FramesEnded,
        /// The child left; the end of its error stream.
        Exit(ChildExit, String),
        /// What a `begin` came to.
        Settled(u64, Result<ReplAnswer, BrowserClientError>),
        Aborted(CancelReason),
    }

    pub(super) fn converse(
        program: &str,
        args: &[String],
        call: ReplCall,
        host: Arc<dyn ReplCallHost>,
        cancel: &CancelToken,
    ) -> Result<ReplDone, ReplFault> {
        let not_started = |why: String| ReplFault::NotStarted(why);
        let mut child = spawn_child(&spec(program, args, &call.process.env))
            .map_err(|error| not_started(error.to_string()))?;
        let pipes = (
            child.take_stdin(),
            child.take_pipe(CHILD_WRITES_NAME),
            child.take_pipe(CHILD_READS_NAME),
        );
        let (Some(stdin), Some(frames), Some(answers)) = pipes else {
            return Err(not_started("a pipe is missing".to_string()));
        };
        let killer = child.killer();
        let (events, arrivals) = mailbox();
        let (later, to_write) = mailbox();
        let _ = later.send(line(start_frame(&call)));

        let posts = events.clone();
        spawn("node-repl-child-frames", move || {
            read_frames(frames, &posts)
        });
        let posts = events.clone();
        spawn("node-repl-child-events", move || watch(&child, &posts));
        spawn("node-repl-child-stdin", move || write_all(stdin, &to_write));
        // The kill ends a write to a child that reads no more; without it the caller would stand in it.
        let (posts, kills) = (events.clone(), killer.clone());
        let _guard = cancel.on_cancel(move |reason| {
            kills.kill_now();
            let _ = posts.send(Event::Aborted(reason.clone()));
        });

        let mut conversation = Conversation {
            host,
            objects: call.objects,
            events,
            later,
            answers,
            ids: HashSet::new(),
            merged: HashSet::new(),
            shared: HashSet::new(),
            metas: HashSet::new(),
            results: HashSet::new(),
        };
        let end = conversation.run(&arrivals);
        killer.kill_now();
        // On the signal nobody waits; an exit has been heard already.
        if !matches!(end, Err(ReplFault::Aborted(_) | ReplFault::Exited { .. })) {
            wait_for_exit(&arrivals);
        }
        end
    }

    /// The host's own list, without the engine's options and without older names of the pipes.
    fn spec(program: &str, args: &[String], env: &[(String, String)]) -> ChildSpec {
        let own = [CHILD_WRITES_NAME, CHILD_READS_NAME, ENGINE_OPTIONS_NAME];
        let env = env.iter().filter(|(name, _)| !own.contains(&name.as_str()));
        let mut spec = ChildSpec::new(program)
            .args(args.iter().cloned())
            .clear_env();
        spec.env = env.cloned().collect();
        spec.extra_pipe(CHILD_WRITES_NAME, PipeDirection::ChildWrites)
            .extra_pipe(CHILD_READS_NAME, PipeDirection::ChildReads)
    }

    fn start_frame(call: &ReplCall) -> Value {
        let objects = call.objects.iter().map(|object| {
            let values = object.values.iter();
            let values: Vec<Value> = values
                .map(|(name, value)| json!([name, encode(value)]))
                .collect();
            let key = match &object.key {
                ReplKey::Name(name) => json!({ "name": name }),
                ReplKey::Symbol(key) => json!({ "symbol": key }),
            };
            json!({
                "number": object.number,
                "key": key,
                "class": object.class,
                "values": values,
                "asks": object.asks,
                "begins": object.begins,
            })
        });
        let mut frame = json!({
            "kind": "start",
            "code": format!("(async () => {{\n{}\n}})()", call.code),
            "syncTimeoutMs": number(sync_budget(call.sync_timeout_ms)),
            "requestMeta": call.request_meta,
            "process": call.process.to_frame(),
            "objects": objects.collect::<Vec<Value>>(),
        });
        let mut env = call.process.env.iter();
        if let Some((_, options)) = env.find(|(name, _)| name == ENGINE_OPTIONS_NAME) {
            frame["engineOptions"] = json!(options);
        }
        frame
    }

    fn answer_frame(
        kind: &str,
        id: u64,
        answer: &Result<ReplAnswer, BrowserClientError>,
    ) -> Vec<u8> {
        line(match answer {
            Ok(answer) => json!({
                "kind": kind,
                "id": id,
                "ok": true,
                "value": encode(&answer.value),
                "merged": answer.merged,
                "surface": answer.surface,
                "shared": answer.shared,
            }),
            Err(error) => json!({
                "kind": kind,
                "id": id,
                "ok": false,
                "error": { "name": error.name(), "message": error.message() },
            }),
        })
    }

    fn line(frame: Value) -> Vec<u8> {
        let mut line = frame.to_string().into_bytes();
        line.push(b'\n');
        line
    }

    // ---- the threads ----

    /// Ends with the pipe, or with the call. A line that the child left unfinished is no frame.
    fn read_frames(pipe: File, events: &Sender<Event>) {
        let mut pipe = BufReader::new(pipe);
        loop {
            let mut line = Vec::new();
            let read = pipe.read_until(b'\n', &mut line);
            if read.is_err() || line.pop() != Some(b'\n') {
                break;
            }
            if events.send(Event::Frame(line)).is_err() {
                return;
            }
        }
        let _ = events.send(Event::FramesEnded);
    }

    /// Keeps twice the last words, so that the engine's own line can leave them before the cut.
    fn watch(child: &RunningChild, events: &Sender<Event>) {
        let mut kept = Vec::new();
        while let Ok(event) = child.events().recv(&CancelToken::new()) {
            match event {
                ChildEvent::Stdout(_) => {}
                ChildEvent::Stderr(chunk) => {
                    kept.extend(chunk);
                    kept.drain(..kept.len().saturating_sub(2 * LAST_WORDS));
                }
                ChildEvent::Exit { status, signal } => {
                    let lines = kept.split_inclusive(|byte| *byte == b'\n');
                    let lines = lines.filter(|line| !line.starts_with(ENGINES_LINE));
                    let last_words = lines.collect::<Vec<&[u8]>>().concat();
                    let surplus = last_words.len().saturating_sub(LAST_WORDS);
                    let last_words = String::from_utf8_lossy(&last_words[surplus..]).into_owned();
                    let exit = ChildExit { status, signal };
                    let _ = events.send(Event::Exit(exit, last_words));
                    return;
                }
            }
        }
    }

    /// Closes the child's standard input when the call has ended.
    fn write_all(mut stdin: impl Write, lines: &Mailbox<Vec<u8>>) {
        while let Ok(line) = lines.recv(&CancelToken::new()) {
            if stdin.write_all(&line).and_then(|()| stdin.flush()).is_err() {
                return;
            }
        }
    }

    fn wait_for_exit(arrivals: &Mailbox<Event>) {
        let end = Instant::now() + EXIT_LIMIT;
        loop {
            let left = end.saturating_duration_since(Instant::now());
            match arrivals.recv_timeout(left, &CancelToken::new()) {
                Ok(Some(Event::Exit(..)) | None) | Err(_) => return,
                Ok(Some(_)) => {}
            }
        }
    }

    // ---- the frames ----

    struct Conversation {
        host: Arc<dyn ReplCallHost>,
        objects: Vec<ReplObject>,
        events: Sender<Event>,
        /// To the child's standard input, by the thread that may stand in the write.
        later: Sender<Vec<u8>>,
        answers: File,
        /// Every id that an `ask` or a `begin` has used.
        ids: HashSet<u64>,
        /// The answers that merged a meta and that the code has not taken yet.
        merged: HashSet<u64>,
        /// The answers that share a part with the sink.
        shared: HashSet<u64>,
        /// The numbers that were handed in.
        metas: HashSet<u64>,
        results: HashSet<u64>,
    }

    impl Conversation {
        fn run(&mut self, arrivals: &Mailbox<Event>) -> Result<ReplDone, ReplFault> {
            let never = CancelToken::new();
            let mut left: Option<(Instant, ReplFault)> = None;
            let mut frames_ended = false;
            loop {
                if let Some((until, fault)) = &left {
                    let now = Instant::now();
                    if frames_ended || now >= *until {
                        return Err(fault.clone());
                    }
                }
                let limit = left.as_ref().map_or(Duration::MAX, |(until, _)| {
                    until.saturating_duration_since(Instant::now())
                });
                let event = if left.is_some() {
                    arrivals.recv_timeout(limit, &never)
                } else {
                    arrivals.recv(&never).map(Some)
                };
                match event {
                    Ok(Some(Event::Frame(frame))) => {
                        if let Some(done) = self.take(&frame)? {
                            return Ok(done);
                        }
                    }
                    Ok(Some(Event::FramesEnded)) => frames_ended = true,
                    Ok(Some(Event::Exit(exit, stderr))) => {
                        let fault = ReplFault::Exited { exit, stderr };
                        left = Some((Instant::now() + REST_LIMIT, fault));
                    }
                    Ok(Some(Event::Settled(id, answer))) => {
                        let frame = answer_frame("settle", id, &answer);
                        self.note(id, &answer);
                        let _ = self.later.send(frame);
                    }
                    Ok(Some(Event::Aborted(reason))) => {
                        return Err(ReplFault::Aborted(abort_reason(&reason)));
                    }
                    Ok(None) => {}
                    Err(error) => return Err(ReplFault::NotStarted(error.to_string())),
                }
            }
        }

        fn note(&mut self, id: u64, answer: &Result<ReplAnswer, BrowserClientError>) {
            if let Ok(answer) = answer {
                if answer.merged {
                    self.merged.insert(id);
                }
                if !answer.shared.is_empty() {
                    self.shared.insert(id);
                }
            }
        }

        /// Acts on one frame; answers with the end if this frame is it.
        fn take(&mut self, frame: &[u8]) -> Result<Option<ReplDone>, ReplFault> {
            let frame: Value = serde_json::from_slice(frame).map_err(|_| Malformed("no JSON"))?;
            let frame = frame.as_object().ok_or(Malformed("no object"))?;
            match text(frame, "kind")? {
                "ask" => {
                    let (id, object, member, args) = self.request(frame, |object| &object.asks)?;
                    let answer = self.host.ask(id, object, &member, args);
                    self.note(id, &answer);
                    // A child that is gone takes no answer; its exit tells the rest.
                    let _ = self.answers.write_all(&answer_frame("answer", id, &answer));
                }
                "begin" => {
                    let (id, object, member, args) =
                        self.request(frame, |object| &object.begins)?;
                    let (host, events) = (self.host.clone(), self.events.clone());
                    spawn("node-repl-child-begin", move || {
                        let answer = host.begin(id, object, &member, args);
                        let _ = events.send(Event::Settled(id, answer));
                    });
                }
                "hand" => {
                    let what = self.handed(frame)?;
                    self.host.handed(what);
                }
                "result" => return Err(OutOfOrder("a result without a call").into()),
                "done" => return self.done(frame).map(Some),
                _ => return Err(Unknown("another kind of frame").into()),
            }
            Ok(None)
        }

        /// The id, the object's number, the member and the arguments of an `ask` or a `begin`.
        fn request(
            &mut self,
            frame: &Map<String, Value>,
            members: impl Fn(&ReplObject) -> &Vec<String>,
        ) -> Result<(u64, u32, String, Vec<JsValue>), ReplFrameError> {
            let id = count(frame.get("id"))?;
            let number = count(frame.get("object"))?;
            let member = text(frame, "member")?;
            let args = list(frame, "args")?;
            let args: Result<Vec<JsValue>, ReplFrameError> = args.iter().map(decode).collect();
            let args = args?;
            let mut objects = self.objects.iter();
            let object = objects
                .find(|object| u64::from(object.number) == number)
                .ok_or(Unknown("an object that the call does not have"))?;
            if !members(object).iter().any(|name| name == member) {
                return Err(Unknown("a member that the object does not have"));
            }
            if !self.ids.insert(id) {
                return Err(OutOfOrder("an id that stands twice"));
            }
            Ok((id, object.number, member.to_string(), args))
        }

        fn handed(&mut self, frame: &Map<String, Value>) -> Result<HandedIn, ReplFrameError> {
            let once = |numbers: &mut HashSet<u64>| {
                let number = count(frame.get("number"))?;
                if numbers.insert(number) {
                    Ok(number)
                } else {
                    Err(OutOfOrder("a number that was handed in before"))
                }
            };
            Ok(match text(frame, "what")? {
                "log" => HandedIn::Log(text(frame, "text")?.to_string()),
                "image" => HandedIn::Image(NodeReplImage {
                    base64: text(frame, "base64")?.to_string(),
                    mime_type: text(frame, "mimeType")?.to_string(),
                }),
                "meta" => HandedIn::Meta(once(&mut self.metas)?),
                "result" => HandedIn::Result(once(&mut self.results)?),
                "merged" => {
                    let id = count(frame.get("id"))?;
                    if !self.merged.remove(&id) {
                        return Err(OutOfOrder("a merge that no answer brought"));
                    }
                    HandedIn::Merged(id)
                }
                _ => return Err(Unknown("another thing handed in")),
            })
        }

        fn done(&self, frame: &Map<String, Value>) -> Result<ReplDone, ReplFault> {
            if let Some(uncaught) = frame.get("uncaught") {
                return Err(uncaught_fault(uncaught)?);
            }
            if frame.contains_key("unsendable") {
                return Err(ReplFault::Unsendable(match text(frame, "unsendable")? {
                    "bigint" => Unsendable::BigInteger,
                    "cycle" => Unsendable::Cycle,
                    _ => return Err(Unknown("another reason for a value that cannot go").into()),
                }));
            }
            let outcome = match frame.get("error") {
                Some(error) => {
                    let error = error.as_object().ok_or(Malformed("an error"))?;
                    Err(NodeReplRunError {
                        name: text(error, "name")?.to_string(),
                        message: text(error, "message")?.to_string(),
                        stack: optional_text(error, "stack")?,
                    })
                }
                None => Ok(optional_text(frame, "result")?),
            };
            let shared = numbered(frame, "shared")?;
            if shared.iter().any(|(id, _)| !self.shared.contains(id)) {
                return Err(OutOfOrder("a shared part that no answer brought").into());
            }
            Ok(ReplDone {
                outcome,
                metas: exactly(numbered(frame, "metas")?, &self.metas)?,
                results: exactly(numbered(frame, "results")?, &self.results)?,
                shared,
            })
        }
    }

    pub(super) fn uncaught_fault(uncaught: &Value) -> Result<ReplFault, ReplFrameError> {
        let uncaught = uncaught.as_object().ok_or(Malformed("an uncaught error"))?;
        let (name, message) = if flag(uncaught, "isError")? {
            let name = text(uncaught, "name")?.to_string();
            (Some(name), text(uncaught, "message")?.to_string())
        } else if flag(uncaught, "rejected")? {
            let name = "UnhandledPromiseRejection".to_string();
            (Some(name), unhandled_rejection(text(uncaught, "text")?))
        } else {
            (None, text(uncaught, "text")?.to_string())
        };
        Ok(ReplFault::Uncaught { name, message })
    }

    /// Each number that was handed in has one value, and no other number has one.
    fn exactly(
        values: Vec<(u64, Value)>,
        handed: &HashSet<u64>,
    ) -> Result<Vec<(u64, Value)>, ReplFrameError> {
        let numbers: HashSet<u64> = values.iter().map(|(number, _)| *number).collect();
        if numbers == *handed && numbers.len() == values.len() {
            Ok(values)
        } else {
            Err(OutOfOrder("values at the end that were not handed in"))
        }
    }

    // ---- the fields ----

    fn text<'a>(frame: &'a Map<String, Value>, name: &str) -> Result<&'a str, ReplFrameError> {
        let text = frame.get(name).and_then(Value::as_str);
        text.ok_or(Malformed("a text is missing"))
    }

    fn optional_text(
        frame: &Map<String, Value>,
        name: &str,
    ) -> Result<Option<String>, ReplFrameError> {
        match frame.get(name) {
            None => Ok(None),
            Some(Value::String(text)) => Ok(Some(text.clone())),
            Some(_) => Err(Malformed("a text of another type")),
        }
    }

    fn flag(frame: &Map<String, Value>, name: &str) -> Result<bool, ReplFrameError> {
        let flag = frame.get(name).and_then(Value::as_bool);
        flag.ok_or(Malformed("a flag is missing"))
    }

    fn count(value: Option<&Value>) -> Result<u64, ReplFrameError> {
        let count = value.and_then(Value::as_u64);
        count.ok_or(Malformed("a number is missing"))
    }

    fn list<'a>(
        frame: &'a Map<String, Value>,
        name: &str,
    ) -> Result<&'a Vec<Value>, ReplFrameError> {
        let list = frame.get(name).and_then(Value::as_array);
        list.ok_or(Malformed("a list is missing"))
    }

    /// A list of pairs of a number and a value.
    fn numbered(
        frame: &Map<String, Value>,
        name: &str,
    ) -> Result<Vec<(u64, Value)>, ReplFrameError> {
        let pairs = list(frame, name)?.iter().map(|pair| {
            let pair = pair.as_array().filter(|pair| pair.len() == 2);
            let pair = pair.ok_or(Malformed("no pair"))?;
            Ok((count(pair.first())?, pair[1].clone()))
        });
        pairs.collect()
    }

    // ---- the values ----

    fn number(value: f64) -> Value {
        canonical(value).map_or(Value::Null, Value::Number)
    }

    fn wrapped(kind: &str, value: impl Into<Value>) -> Value {
        json!({ "$": kind, "v": value.into() })
    }

    /// JSON where JSON holds the value, else `{"$": kind, "v": ...}`.
    fn encode(value: &JsValue) -> Value {
        match value {
            JsValue::Undefined => json!({ "$": "undefined" }),
            JsValue::Null => Value::Null,
            JsValue::Bool(value) => Value::Bool(*value),
            JsValue::Number(value) if value.is_nan() => wrapped("number", "NaN"),
            JsValue::Number(value) if value.is_infinite() => {
                let text = if *value > 0.0 {
                    "Infinity"
                } else {
                    "-Infinity"
                };
                wrapped("number", text)
            }
            JsValue::Number(value) if *value == 0.0 && value.is_sign_negative() => {
                wrapped("number", "-0")
            }
            JsValue::Number(value) => number(*value),
            JsValue::String(value) => Value::String(value.clone()),
            JsValue::Array(values) => Value::Array(values.iter().map(encode).collect()),
            JsValue::Object(members) => {
                let object = members.iter();
                let object: Map<String, Value> = object
                    .map(|(name, value)| (name.clone(), encode(value)))
                    .collect();
                if object.contains_key("$") {
                    wrapped("object", object)
                } else {
                    Value::Object(object)
                }
            }
            JsValue::RegExp { source, flags } => {
                wrapped("regexp", json!({ "source": source, "flags": flags }))
            }
            JsValue::Function(source) => wrapped("function", source.as_str()),
            // An object of the program goes by its number, which step 6 gives; until then its JSON.
            JsValue::Locator(_) => value.to_json().unwrap_or(Value::Null),
            JsValue::Bytes(bytes) => wrapped("bytes", base64_encode(bytes)),
        }
    }

    fn decode(value: &Value) -> Result<JsValue, ReplFrameError> {
        const WRONG: ReplFrameError = Malformed("a wrapped value");
        let members = match value {
            Value::Array(values) => {
                let values: Result<Vec<JsValue>, ReplFrameError> =
                    values.iter().map(decode).collect();
                return values.map(JsValue::Array);
            }
            Value::Object(members) => members,
            value => return Ok(JsValue::from(value.clone())),
        };
        let object = |members: &Map<String, Value>| {
            let members = members.iter();
            let members: Result<Vec<(String, JsValue)>, ReplFrameError> = members
                .map(|(name, value)| Ok((name.clone(), decode(value)?)))
                .collect();
            members.map(JsValue::Object)
        };
        let Some(kind) = members.get("$") else {
            return object(members);
        };
        let content = members.get("v");
        let content_text = content.and_then(Value::as_str);
        Ok(match kind.as_str().ok_or(WRONG)? {
            "undefined" => JsValue::Undefined,
            "number" => JsValue::Number(match content_text.ok_or(WRONG)? {
                "NaN" => f64::NAN,
                "Infinity" => f64::INFINITY,
                "-Infinity" => f64::NEG_INFINITY,
                "-0" => -0.0,
                _ => return Err(WRONG),
            }),
            "object" => object(content.and_then(Value::as_object).ok_or(WRONG)?)?,
            "regexp" => {
                let content = content.and_then(Value::as_object).ok_or(WRONG)?;
                JsValue::RegExp {
                    source: text(content, "source")?.to_string(),
                    flags: text(content, "flags")?.to_string(),
                }
            }
            "function" => JsValue::Function(content_text.ok_or(WRONG)?.to_string()),
            "bytes" => JsValue::Bytes(base64_to_bytes(content_text.ok_or(WRONG)?)),
            _ => return Err(WRONG),
        })
    }
}

/// The error that the reason of a signal is in the original. `User`, `Shutdown` and `Superseded` stand for
/// an `abort()` without a reason, for which node makes an error of its own; a text becomes an `AbortError`.
pub fn abort_reason(reason: &CancelReason) -> NodeReplRunError {
    let (name, message) = match reason {
        CancelReason::User | CancelReason::Shutdown | CancelReason::Superseded => {
            ("AbortError", "This operation was aborted")
        }
        CancelReason::Timeout => ("TimeoutError", "The operation was aborted due to timeout"),
        CancelReason::Other(text) => ("AbortError", text.as_str()),
        CancelReason::Fault { message, .. } => ("Error", message.as_str()),
    };
    NodeReplRunError {
        name: name.to_string(),
        message: message.to_string(),
        stack: None,
    }
}

/// The milliseconds that the code may run without giving control back.
pub fn sync_budget(sync_timeout_ms: Option<f64>) -> f64 {
    sync_timeout_ms.unwrap_or(5_000.0).trunc().max(1.0)
}

/// Node's sentence for a rejection that nobody handled, around the text of what is no error.
pub fn unhandled_rejection(text: &str) -> String {
    format!(
        "This error originated either by throwing inside of an async function without a catch block, or by \
         rejecting a promise which was not handled with .catch(). The promise rejected with the reason \
         \"{text}\"."
    )
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    use serde_json::json;
    use zc_rt::mailbox::mailbox;
    use zc_rt::registry::spawn;

    use super::super::node_repl_runtime_helpers::create_restricted_process_facade;
    use super::*;

    const LIMIT: Duration = Duration::from_secs(10);
    const LARGE: usize = 200_000;

    /// What every scripted child begins with: `out FRAME`, and `answer NAME`, which reads one line.
    const PRELUDE: &str = r#"
        out() { printf '%s\n' "$1" >"/dev/fd/$NODE_REPL_CHILD_WRITES"; }
        answer() { read -r "$1" <"/dev/fd/$NODE_REPL_CHILD_READS"; }
        read -r start
        out '{"kind":"hand","what":"log","text":"'"$$"'"}'
    "#;

    /// Answers by the member's name and keeps what it was asked and handed.
    #[derive(Default)]
    struct Host {
        asked: Mutex<Vec<Value>>,
        handed: Mutex<Vec<HandedIn>>,
        /// Fires with the first thing that is handed in.
        cancels: Option<CancelToken>,
    }

    impl Host {
        fn answers(
            &self,
            way: &str,
            id: u64,
            object: u32,
            member: &str,
            args: Vec<JsValue>,
        ) -> Result<ReplAnswer, BrowserClientError> {
            let args = JsValue::Array(args).to_json().unwrap_or(Value::Null);
            let asked = json!([way, id, object, member, args]);
            self.asked.lock().unwrap().push(asked);
            let answer = |value, merged, shared: &[&str]| ReplAnswer {
                value,
                merged,
                surface: merged,
                shared: shared.iter().map(|name| name.to_string()).collect(),
            };
            match member {
                "bytes" => Ok(answer(JsValue::Bytes(vec![1, 2]), false, &[])),
                "merge" => Ok(answer(
                    JsValue::object([("url", "u".into())]),
                    true,
                    &["url"],
                )),
                "large" => Ok(answer("x".repeat(LARGE).as_str().into(), false, &[])),
                _ => Err(BrowserClientError::type_error("no")),
            }
        }

        /// The child's number, which every scripted child hands in first.
        fn child(&self) -> PathBuf {
            match self.handed.lock().unwrap().first() {
                Some(HandedIn::Log(number)) => PathBuf::from(format!("/proc/{number}")),
                other => panic!("no number of the child: {other:?}"),
            }
        }

        fn handed_after_the_number(&self) -> Vec<HandedIn> {
            self.handed.lock().unwrap()[1..].to_vec()
        }
    }

    impl ReplCallHost for Host {
        fn ask(
            &self,
            id: u64,
            object: u32,
            member: &str,
            args: Vec<JsValue>,
        ) -> Result<ReplAnswer, BrowserClientError> {
            self.answers("ask", id, object, member, args)
        }

        fn begin(
            &self,
            id: u64,
            object: u32,
            member: &str,
            args: Vec<JsValue>,
        ) -> Result<ReplAnswer, BrowserClientError> {
            self.answers("begin", id, object, member, args)
        }

        fn handed(&self, what: HandedIn) {
            self.handed.lock().unwrap().push(what);
            if let Some(cancel) = &self.cancels {
                cancel.cancel(CancelReason::Timeout);
            }
        }
    }

    fn texts(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    fn call() -> ReplCall {
        let env = [
            ("PATH", "/usr/bin:/bin"),
            ("BUN_OPTIONS", "--preload=x"),
            ("7", "seven"),
            ("NODE_REPL_CHILD_READS", "999"),
        ];
        let env = env.map(|(name, value)| (name.to_string(), value.to_string()));
        ReplCall {
            code: "1 + 1".to_string(),
            request_meta: json!({ "a": 1 }).as_object().unwrap().clone(),
            sync_timeout_ms: Some(0.5),
            process: create_restricted_process_facade(texts(&["host"]), env.to_vec(), 42),
            objects: vec![ReplObject {
                number: 7,
                key: ReplKey::Symbol("bridge".to_string()),
                class: "Bridge".to_string(),
                values: vec![("none".to_string(), JsValue::Undefined)],
                asks: texts(&["bytes", "refuse"]),
                begins: texts(&["merge", "large"]),
            }],
        }
    }

    fn run_program(
        program: &str,
        script: &str,
        host: &Arc<Host>,
        cancel: &CancelToken,
    ) -> Result<ReplDone, ReplFault> {
        let executor = IifeContextExecutor {
            program: program.to_string(),
            args: vec!["-c".to_string(), format!("{PRELUDE}{script}")],
        };
        let (host, cancel) = (host.clone(), cancel.clone());
        let (sender, answers) = mailbox();
        spawn("executors-test-run", move || {
            let _ = sender.send(executor.run(call(), host, &cancel));
        });
        let answer = answers.recv_timeout(LIMIT, &CancelToken::new());
        answer.unwrap().expect("the call ends within the limit")
    }

    fn run(script: &str, host: &Arc<Host>) -> Result<ReplDone, ReplFault> {
        run_program("/bin/sh", script, host, &CancelToken::new())
    }

    fn done(outcome: Option<&str>) -> ReplDone {
        ReplDone {
            outcome: Ok(outcome.map(str::to_string)),
            metas: Vec::new(),
            results: Vec::new(),
            shared: Vec::new(),
        }
    }

    #[test]
    fn a_call_is_asked_answered_and_ended_by_its_frames() {
        let host = Arc::new(Host::default());
        let script = r#"
            out '{"kind":"ask","id":1,"object":7,"member":"bytes","args":['"$start"']}'
            answer one
            out '{"kind":"ask","id":2,"object":7,"member":"refuse","args":[{"$":"undefined"},{"$":"number","v":"-0"},{"$":"bytes","v":"AQI="},{"$":"object","v":{"$":1}}]}'
            answer two
            out '{"kind":"hand","what":"meta","number":1}'
            out '{"kind":"begin","id":3,"object":7,"member":"merge","args":[]}'
            read -r three
            out '{"kind":"hand","what":"merged","id":3}'
            out '{"kind":"hand","what":"image","base64":"AQI=","mimeType":"image/png"}'
            out '{"kind":"hand","what":"result","number":2}'
            out '{"kind":"done","result":"2","metas":[[1,'"$one"']],"results":[[2,['"$two,$three"']]],"shared":[[3,{"url":"v"}]]}'
            exec sleep 600
        "#;
        let answer = run(script, &host).unwrap();
        assert_eq!(
            answer,
            ReplDone {
                metas: vec![(
                    1,
                    json!({ "kind": "answer", "id": 1, "ok": true, "value": { "$": "bytes", "v": "AQI=" },
                        "merged": false, "surface": false, "shared": [] })
                )],
                results: vec![(
                    2,
                    json!([
                        { "kind": "answer", "id": 2, "ok": false,
                            "error": { "name": "TypeError", "message": "no" } },
                        { "kind": "settle", "id": 3, "ok": true, "value": { "url": "u" },
                            "merged": true, "surface": true, "shared": ["url"] },
                    ])
                )],
                shared: vec![(3, json!({ "url": "v" }))],
                ..done(Some("2"))
            }
        );
        assert_eq!(
            host.handed_after_the_number(),
            [
                HandedIn::Meta(1),
                HandedIn::Merged(3),
                HandedIn::Image(NodeReplImage {
                    base64: "AQI=".to_string(),
                    mime_type: "image/png".to_string(),
                }),
                HandedIn::Result(2),
            ]
        );
        let env = json!([
            ["PATH", "/usr/bin:/bin"],
            ["BUN_OPTIONS", "--preload=x"],
            ["7", "seven"],
            ["NODE_REPL_CHILD_READS", "999"],
        ]);
        let start = json!({
            "kind": "start",
            "code": "(async () => {\n1 + 1\n})()",
            "syncTimeoutMs": 1,
            "requestMeta": { "a": 1 },
            "process": { "argv": ["host"], "env": env, "execArgv": [], "pid": 42 },
            "engineOptions": "--preload=x",
            "objects": [{ "number": 7, "key": { "symbol": "bridge" }, "class": "Bridge",
                "values": [["none", null]], "asks": ["bytes", "refuse"], "begins": ["merge", "large"] }],
        });
        assert_eq!(
            *host.asked.lock().unwrap(),
            [
                json!(["ask", 1, 7, "bytes", [start]]),
                json!(["ask", 2, 7, "refuse", [null, 0, { "0": 1, "1": 2 }, { "$": 1 }]]),
                json!(["begin", 3, 7, "merge", []]),
            ]
        );
        assert!(!host.child().exists(), "the child is gone");
    }

    #[test]
    fn a_wrong_frame_ends_the_call_by_name_and_kills_the_child() {
        const MALFORMED: &str = "node_repl child sent a frame that is malformed: ";
        const UNKNOWN: &str = "node_repl child sent a frame that is unknown: ";
        const OUT_OF_ORDER: &str = "node_repl child sent a frame that is out of order: ";
        let cases = [
            (MALFORMED, "secret"),
            (MALFORMED, r#"["secret"]"#),
            (MALFORMED, r#"{"id":"secret"}"#),
            (
                MALFORMED,
                r#"{"kind":"ask","id":1,"object":7,"member":"bytes"}"#,
            ),
            (
                MALFORMED,
                r#"{"kind":"ask","id":-1,"object":7,"member":"bytes","args":[]}"#,
            ),
            (
                MALFORMED,
                r#"{"kind":"ask","id":1,"object":7,"member":"bytes","args":[{"$":"secret"}]}"#,
            ),
            (MALFORMED, r#"{"kind":"hand","what":"log"}"#),
            (
                MALFORMED,
                r#"{"kind":"done","result":5,"metas":[],"results":[],"shared":[]}"#,
            ),
            (MALFORMED, r#"{"kind":"done","result":"2"}"#),
            (UNKNOWN, r#"{"kind":"secret"}"#),
            (UNKNOWN, r#"{"kind":"hand","what":"secret"}"#),
            (
                UNKNOWN,
                r#"{"kind":"ask","id":1,"object":8,"member":"bytes","args":[]}"#,
            ),
            (
                UNKNOWN,
                r#"{"kind":"ask","id":1,"object":7,"member":"merge","args":[]}"#,
            ),
            (
                UNKNOWN,
                r#"{"kind":"begin","id":1,"object":7,"member":"secret","args":[]}"#,
            ),
            (OUT_OF_ORDER, r#"{"kind":"result","id":1,"ok":true}"#),
            (OUT_OF_ORDER, r#"{"kind":"hand","what":"merged","id":1}"#),
            (
                OUT_OF_ORDER,
                r#"{"kind":"done","metas":[[1,{}]],"results":[],"shared":[]}"#,
            ),
            (
                OUT_OF_ORDER,
                "{\"kind\":\"hand\",\"what\":\"meta\",\"number\":1}\n{\"kind\":\"hand\",\"what\":\"meta\",\"number\":1}",
            ),
            (
                OUT_OF_ORDER,
                "{\"kind\":\"begin\",\"id\":1,\"object\":7,\"member\":\"merge\",\"args\":[]}\n{\"kind\":\"ask\",\"id\":1,\"object\":7,\"member\":\"bytes\",\"args\":[]}",
            ),
        ];
        for (expected, frames) in cases {
            let host = Arc::new(Host::default());
            let fault = run(&format!("out '{frames}'\nexec sleep 600"), &host).unwrap_err();
            let text = fault.to_string();
            assert!(matches!(fault, ReplFault::Frame(_)), "{frames}: {fault:?}");
            assert!(text.starts_with(expected), "{frames}: {text}");
            assert!(!text.contains("secret"), "{frames}: {text}");
            assert!(!host.child().exists(), "{frames}: the child is gone");
        }
    }

    #[test]
    fn a_child_that_leaves_without_an_end_is_reported_with_its_last_words() {
        let host = Arc::new(Host::default());
        let script = r#"
            echo "shown to nobody"
            out '{"kind":"hand","what":"log","text":"kept"}'
            printf '%05000d' 0 >&2
            echo END >&2
            exit 3
        "#;
        let fault = run(script, &host).unwrap_err();
        let text = fault.to_string();
        let ReplFault::Exited { exit, stderr } = fault else {
            panic!("{fault:?}");
        };
        assert_eq!((exit.status, exit.signal), (Some(3), None));
        assert_eq!(stderr, format!("{}END\n", "0".repeat(4_092)));
        assert_eq!(
            text,
            format!(
                "node_repl worker exited before returning a result (3)\n{}",
                stderr.trim()
            )
        );
        assert_eq!(
            host.handed_after_the_number(),
            [HandedIn::Log("kept".to_string())]
        );
    }

    /// The engine's line is taken from lanes/t18/bun_child_start_probe.out, up to its first comma: an engine
    /// that words it differently fails here once the record is taken again.
    #[test]
    fn the_engines_own_line_and_a_quiet_exit_add_nothing_to_the_text() {
        let rows = include_str!("../../../../lanes/t18/bun_child_start_probe.out").lines();
        let mut rows = rows.map(|line| serde_json::from_str::<Value>(line).unwrap());
        let row = rows.find(|row| row["name"] == "project_all_off").unwrap();
        let (line, _) = row["stderr"].as_str().unwrap().split_once(',').unwrap();
        let text = |script: String| run(&script, &Arc::new(Host::default())).unwrap_err();
        let sentence = "node_repl worker exited before returning a result";
        let fault = text(format!("echo '{line}' >&2; echo own >&2; exit 4"));
        assert_eq!(fault.to_string(), format!("{sentence} (4)\nown"));
        let fault = text("echo own >&2; exit 0".to_string());
        assert_eq!(fault.to_string(), format!("{sentence} (0)"));
        let fault = text("echo own >&2; kill -9 $$".to_string());
        assert_eq!(fault.to_string(), format!("{sentence} (signal 9)\nown"));
    }

    #[test]
    fn the_signal_ends_a_call_whose_child_never_answers() {
        let cancel = CancelToken::new();
        let host = Arc::new(Host {
            cancels: Some(cancel.clone()),
            ..Host::default()
        });
        let fault = run_program("/bin/sh", "exec sleep 600", &host, &cancel).unwrap_err();
        let expected = NodeReplRunError {
            name: "TimeoutError".to_string(),
            message: "The operation was aborted due to timeout".to_string(),
            stack: None,
        };
        assert_eq!(fault, ReplFault::Aborted(expected));
        let started = Instant::now();
        while host.child().exists() {
            assert!(started.elapsed() < LIMIT, "the child is killed");
            CancelToken::new().wait(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_signal_that_fired_before_starts_nothing() {
        let (host, cancel) = (Arc::new(Host::default()), CancelToken::new());
        let program = "/nonexistent/program";
        let fault = run_program(program, "", &host, &cancel).unwrap_err();
        let text = fault.to_string();
        assert!(matches!(fault, ReplFault::NotStarted(_)), "{fault:?}");
        assert!(text.contains("No such file"), "{text}");
        cancel.cancel(CancelReason::Other("stopped".to_string()));
        let fault = run_program(program, "", &host, &cancel).unwrap_err();
        assert_eq!(
            fault,
            ReplFault::Aborted(NodeReplRunError {
                name: "AbortError".to_string(),
                message: "stopped".to_string(),
                stack: None,
            })
        );
    }

    /// The child reads its standard input only after an answer that comes by the other pipe.
    #[test]
    fn a_large_value_for_later_does_not_hold_up_an_answer() {
        let host = Arc::new(Host::default());
        let script = r#"
            out '{"kind":"begin","id":1,"object":7,"member":"large","args":[]}'
            sleep 0.2
            out '{"kind":"ask","id":2,"object":7,"member":"bytes","args":[]}'
            answer two
            read -r one
            out '{"kind":"done","result":"'"${#one}"'","metas":[],"results":[],"shared":[]}'
            exec sleep 600
        "#;
        let frame = json!({ "kind": "settle", "id": 1, "ok": true, "value": "x".repeat(LARGE),
            "merged": false, "surface": false, "shared": [] });
        let length = frame.to_string().len().to_string();
        assert_eq!(run(script, &host), Ok(done(Some(&length))));
    }

    #[test]
    fn the_child_starts_with_the_hosts_names_but_for_three() {
        let host = Arc::new(Host::default());
        let script = r#"
            names=$(tr '\0' '\n' </proc/$$/environ | cut -d= -f1 | sort | tr '\n' ' ')
            out '{"kind":"done","result":"'"$names"'","metas":[],"results":[],"shared":[]}'
            exec sleep 600
        "#;
        let expected = "7 NODE_REPL_CHILD_READS NODE_REPL_CHILD_WRITES PATH ";
        assert_eq!(run(script, &host), Ok(done(Some(expected))));
    }

    #[test]
    fn what_nobody_handled_and_what_cannot_be_sent_end_the_call() {
        let uncaught = |name: Option<&str>, message: &str| ReplFault::Uncaught {
            name: name.map(str::to_string),
            message: message.to_string(),
        };
        let five = unhandled_rejection("5");
        let cases = [
            (
                r#""uncaught":{"isError":true,"name":"RangeError","message":"own"}"#,
                uncaught(Some("RangeError"), "own"),
            ),
            (
                r#""uncaught":{"isError":false,"rejected":true,"text":"5"}"#,
                uncaught(Some("UnhandledPromiseRejection"), &five),
            ),
            (
                r#""uncaught":{"isError":false,"rejected":false,"text":"late"}"#,
                uncaught(None, "late"),
            ),
            (
                r#""unsendable":"bigint""#,
                ReplFault::Unsendable(Unsendable::BigInteger),
            ),
            (
                r#""unsendable":"cycle""#,
                ReplFault::Unsendable(Unsendable::Cycle),
            ),
        ];
        for (end, expected) in cases {
            let script = format!("out '{{\"kind\":\"done\",{end}}}'\nexec sleep 600");
            assert_eq!(run(&script, &Arc::new(Host::default())), Err(expected));
        }
        let script = r#"
            out '{"kind":"done","error":{"name":"E","message":"m","stack":"s"},"metas":[],"results":[],"shared":[]}'
            exec sleep 600
        "#;
        let error = NodeReplRunError {
            name: "E".to_string(),
            message: "m".to_string(),
            stack: Some("s".to_string()),
        };
        let expected = ReplDone {
            outcome: Err(error),
            ..done(None)
        };
        assert_eq!(run(script, &Arc::new(Host::default())), Ok(expected));
    }

    /// lanes/t18/bun_child_form_probe.out, the rows of node of kind `uncaught`.
    #[test]
    fn a_rejection_is_worded_as_node_words_it() {
        let rows = include_str!("../../../../lanes/t18/bun_child_form_probe.out").lines();
        let rows = rows.map(|line| serde_json::from_str::<Value>(line).unwrap());
        let mut worded = 0;
        for row in rows.filter(|row| row["kind"] == "uncaught" && row["runtime"] == "node") {
            let error = &row["events"][0]["error"];
            if error["name"] != "UnhandledPromiseRejection" {
                continue;
            }
            let message = error["message"].as_str().unwrap();
            let (_, text) = message.split_once("the reason \"").unwrap();
            assert_eq!(
                unhandled_rejection(text.strip_suffix("\".").unwrap()),
                message
            );
            worded += 1;
        }
        assert_eq!(worded, 9);
    }

    // ---- the child's text against the original ----

    fn rows_of(record: &str) -> Vec<Value> {
        let rows = record.lines();
        rows.map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    fn child_rows() -> Vec<Value> {
        rows_of(include_str!(
            "../../../../lanes/t18/node_repl_child_probe.out"
        ))
    }

    /// The records of the original by the name that a row of the child's record has in `of`; the version of
    /// node that the original pins, 24.14.0, is not measured in any.
    fn original_rows(of: &str) -> Vec<Value> {
        let record = match of {
            "helpers" => include_str!("../../../../lanes/t18/node_repl_helpers_probe.out"),
            "late_change" => include_str!("../../../../lanes/t18/node_repl_late_change_probe.out"),
            "end" => include_str!("../../../../lanes/t18/node_repl_end_probe.out"),
            "clone_more" => include_str!("../../../../lanes/t18/node_repl_clone_more_probe.out"),
            "missing_module" => {
                include_str!("../../../../lanes/t18/node_repl_missing_module_probe.out")
            }
            "missing_module_more" => {
                include_str!("../../../../lanes/t18/node_repl_missing_module_more_probe.out")
            }
            "host" => concat!(
                include_str!("../../../../lanes/t18/node_repl_host_probe.out"),
                include_str!("../../../../lanes/t18/node_repl_host_more_probe.out")
            ),
            other => panic!("no record of the original for {other}"),
        };
        rows_of(record)
    }

    fn text_of(value: &Value) -> &str {
        value.as_str().unwrap_or_default()
    }

    /// `kind:name`; a row of a missing module is named by its way and its specifier.
    fn key_of(row: &Value) -> String {
        let kind = row["kind"].as_str().unwrap_or("end");
        match row["way"].as_str() {
            Some(way) => format!("{kind}:{way}:{}", text_of(&row["specifier"])),
            None => format!("{kind}:{}", text_of(&row["name"])),
        }
    }

    /// What the reader of an answer is told: the content, whether it is an error, the meta in its order
    /// without the server's name.
    fn told(answer: &Value) -> String {
        let meta = answer["_meta"].as_object().into_iter().flatten();
        let meta: Vec<_> = meta
            .filter(|(name, _)| *name != "io.modelcontextprotocol/serverInfo")
            .collect();
        let is_error = answer["isError"].as_bool().unwrap_or(false);
        json!([answer["content"], is_error, meta]).to_string()
    }

    /// The original's side and the child's side of a row.
    fn both_sides(original: &Value, child: &Value) -> (String, String) {
        let (run, uncaught) = (&child["run"], &child["uncaught"]);
        let said = &child["answer"]["content"][0]["text"];
        match (text_of(&child["of"]), text_of(&child["kind"])) {
            (_, "caught") => {
                let seen = text_of(said).strip_prefix("=> ").unwrap_or_default();
                let seen: Value = serde_json::from_str(seen).unwrap();
                (original["seen"].to_string(), seen.to_string())
            }
            (_, "bun") => {
                let end = |it: &Value| match &it["result"] {
                    Value::Null => it["error"]["message"].to_string(),
                    result => result.to_string(),
                };
                (end(&original["answer"]), end(run))
            }
            (_, "facade") => (original["answer"].to_string(), said.to_string()),
            ("helpers", _) => {
                let rejects = match uncaught {
                    Value::Null => Value::Null,
                    it => format!("{}: {}", text_of(&it["name"]), text_of(&it["message"])).into(),
                };
                let run = json!([run["result"], run["logs"], run["error"], rejects]);
                let names = ["result", "logs", "error", "the_run_itself_rejects"];
                (
                    json!(names.map(|name| &original[name])).to_string(),
                    run.to_string(),
                )
            }
            _ => {
                let theirs = match &original["answer"] {
                    Value::Null => original.to_string(),
                    answer if answer["result"].is_null() => answer.to_string(),
                    answer => told(&answer["result"]),
                };
                let ours = match (&child["answer"], uncaught) {
                    (Value::Null, Value::Null) => child.to_string(),
                    (Value::Null, it) => {
                        let text = it["message"].as_str().unwrap_or(text_of(&it["text"]));
                        told(
                            &json!({ "content": [{ "type": "text", "text": text }], "isError": true }),
                        )
                    }
                    (answer, _) => told(answer),
                };
                (theirs, ours)
            }
        }
    }

    const PATH_OF_THE_FILE_THAT_IMPORTS: &str = "the path of the file that imports";

    /// The rows in which the child and the original part, by their causes. Those of
    /// [`PATH_OF_THE_FILE_THAT_IMPORTS`] are known by being the same but for that path.
    const PARTED: [(&str, &[&str]); 10] = [
        (
            "the engine's require stack of a module missing inside a file names that file alone",
            &["caught:require:./asks_for_a_missing_one.cjs"],
        ),
        (
            "the probe's host gives values of its own",
            &["facade:argv", "facade:pid"],
        ),
        (
            "the engine words its own errors",
            &["error:range", "error:syntax"],
        ),
        (
            "the original never answers",
            &["clone:clone_bigint", "clone:clone_cycle"],
        ),
        (
            "the original's MCP server refuses its own result; no part of the child",
            &[
                "result:result_block_without_a_type_added_after",
                "result:result_content_made_a_number_after",
            ],
        ),
        (
            "the original's session ran under the engine, where nothing refuses its names; the probe adds a global",
            &[
                "bun:names_of_the_context",
                "bun:the_name_in_import",
                "bun:the_name_in_require",
            ],
        ),
        (
            "half of a surrogate pair leaves as U+FFFD",
            &["end:half_a_pair"],
        ),
        (
            "the child leaves with 0, and Rust words it",
            &["a:a_wait_on_nothing_ends_the_worker"],
        ),
        (
            "an error that nobody handled is an error of the protocol, and Rust words it",
            &[
                "b:b_rejection_then_a_wait",
                "b:b_rejection_with_a_text",
                "b:b_throw_in_a_timer",
            ],
        ),
        (
            "the session adds the text of the reset",
            &[
                "c:c_loop_against_a_longer_budget",
                "c:c_loop_against_the_budget",
                "c:c_loop_caught_by_the_code",
            ],
        ),
    ];

    #[test]
    fn the_child_does_what_the_original_does_but_for_the_rows_named_here() {
        let mut same = 0;
        let mut parted: Vec<(&str, String)> = Vec::new();
        let mut unnamed = Vec::new();
        for child in child_rows() {
            let of = text_of(&child["of"]);
            if of == "text" || of == "own" {
                continue;
            }
            let key = key_of(&child);
            let original = original_rows(of).into_iter().find(|row| {
                key_of(row) == key && (row["runtime"] == "node" || row["engine"] == "own_global")
            });
            let original = original.unwrap_or_else(|| panic!("no row of the original: {of} {key}"));
            let (theirs, ours) = both_sides(&original, &child);
            let named = PARTED.iter().find(|(_, keys)| keys.contains(&key.as_str()));
            if theirs == ours {
                same += 1;
            } else if theirs.replace("SCRATCH/server.mjs", "SCRATCH/[eval]") == ours {
                parted.push((PATH_OF_THE_FILE_THAT_IMPORTS, key));
            } else if let Some((cause, _)) = named {
                parted.push((cause, key));
            } else {
                unnamed.push(format!("{key}\n  {theirs}\n  {ours}"));
            }
        }
        assert!(unnamed.is_empty(), "{}", unnamed.join("\n"));
        for (cause, keys) in PARTED {
            let rows = parted.iter().filter(|(it, _)| *it == cause);
            let mut rows: Vec<&str> = rows.map(|(_, key)| key.as_str()).collect();
            rows.sort_unstable();
            assert_eq!(rows, keys, "{cause}");
        }
        let paths = parted.iter();
        let paths = paths.filter(|(cause, _)| *cause == PATH_OF_THE_FILE_THAT_IMPORTS);
        assert_eq!((same, parted.len(), paths.count()), (245, 43, 23));
    }

    /// The record names the text that it was taken from. A changed text needs a new record.
    #[test]
    fn the_childs_text_is_the_one_that_its_record_was_taken_from() {
        let row = child_rows().swap_remove(0);
        let hash = NODE_REPL_CHILD
            .bytes()
            .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
                (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3)
            });
        assert_eq!(
            row,
            json!({
                "of": "text",
                "length": NODE_REPL_CHILD.len(),
                "fnv1a64": format!("{hash:016x}"),
                "switches": ENGINE_SWITCHES,
            })
        );
    }

    /// The rows of kind `b` that part above: what the child reports gets the sentence of the original.
    #[test]
    fn what_the_child_reports_as_unhandled_reads_as_in_the_original() {
        let originals = original_rows("host");
        let mut worded = 0;
        for child in child_rows() {
            if child["of"] != "host" || child["uncaught"].is_null() {
                continue;
            }
            let mut originals = originals.iter();
            let original = originals
                .find(|row| row["runtime"] == "node" && row["name"] == child["name"])
                .unwrap();
            let fault = child::uncaught_fault(&child["uncaught"]).unwrap();
            assert_eq!(fault.to_string(), original["answer"]["error"]["message"]);
            worded += 1;
        }
        assert_eq!(worded, 3);
    }

    /// The cases without a row of the original: the environment, the pipes, the objects of the program.
    #[test]
    fn the_childs_own_cases_stand_in_its_record() {
        let rows = child_rows();
        let row = |name: &str| rows.iter().find(|row| row["name"] == name).unwrap();
        let results = [
            (
                "names_of_the_facades_environment",
                "HOME PATH TMPDIR ZCODE_PLUGIN_ROOT",
            ),
            (
                "names_with_the_engines_options",
                "HOME PATH TMPDIR ZCODE_PLUGIN_ROOT BUN_OPTIONS",
            ),
            ("the_preload_of_the_engines_options", "[true,null]"),
            ("a_process_of_the_code", "TMPDIR"),
            (
                "a_process_of_the_code_with_the_engines_options",
                "TMPDIR BUN_OPTIONS",
            ),
            ("an_ask_while_a_begin_is_open", "[1,300000]"),
            ("request_meta", r#"{"session_id":"s1"}"#),
        ];
        for (name, result) in results {
            assert_eq!(row(name)["run"]["result"], result, "{name}");
        }
        let left = json!({ "status": 0, "signal": null });
        for name in [
            "a_begin_that_is_answered_lets_it_leave",
            "the_end_of_the_host_during_a_begin",
        ] {
            assert_eq!(row(name)["exit"], left, "{name}");
        }
        assert_eq!(row("a_begin_holds_the_child")["no_end_within_ms"], 1_500);
        assert_eq!(
            row("a_merge_without_a_surface_leaves_the_codes_own_live")["run"]["responseMeta"],
            json!({ "zcode/toolSurface": { "kind": "changed" }, "plain": 1 })
        );
    }

    /// A named difference: a process that the code started outlives the original's call, whether it was
    /// started plain or detached (lanes/t18/node_repl_started_probe.out); here it dies with the child.
    #[test]
    fn what_the_code_started_dies_with_the_call() {
        let rows = rows_of(include_str!(
            "../../../../lanes/t18/node_repl_started_probe.out"
        ));
        let mut rows = rows.iter();
        assert!(rows.all(|row| row["was_started"] == true && row["lives_after_the_call"] == true));

        let (host, cancel) = (Arc::new(Host::default()), CancelToken::new());
        let (handed, limit) = (host.clone(), cancel.clone());
        spawn("executors-test-limit", move || {
            let started = Instant::now();
            while handed.handed.lock().unwrap().len() < 3 && started.elapsed() < LIMIT {
                CancelToken::new().wait(Duration::from_millis(5));
            }
            limit.cancel(CancelReason::Timeout);
        });
        let script = r#"
            sleep 600 &
            out '{"kind":"hand","what":"log","text":"'"$!"'"}'
            setsid sleep 600 &
            out '{"kind":"hand","what":"log","text":"'"$!"'"}'
            wait
        "#;
        let fault = run_program("/bin/sh", script, &host, &cancel).unwrap_err();
        assert!(matches!(fault, ReplFault::Aborted(_)), "{fault:?}");
        let started = host.handed_after_the_number();
        assert_eq!(started.len(), 2);
        for process in started {
            let HandedIn::Log(number) = process else {
                panic!("no number: {process:?}");
            };
            let process = PathBuf::from(format!("/proc/{number}"));
            let since = Instant::now();
            while process.exists() {
                assert!(since.elapsed() < LIMIT, "{number} is killed");
                CancelToken::new().wait(Duration::from_millis(5));
            }
        }
    }

    /// One argument of a program takes at most 131,071 bytes (lanes/t18/bun_child_start_probe.out).
    #[test]
    fn the_engine_is_started_with_its_switches_and_a_text_that_one_argument_takes() {
        let executor = IifeContextExecutor::new("bun");
        let (text, switches) = executor.args.split_last().unwrap();
        assert_eq!(executor.program, "bun");
        assert_eq!(switches[..4], ENGINE_SWITCHES);
        assert_eq!(switches[4..], ["-e"]);
        assert!(text.len() < 131_072, "{}", text.len());
        assert!(text.is_ascii());
        for name in [CHILD_WRITES_NAME, CHILD_READS_NAME, ENGINE_OPTIONS_NAME] {
            assert!(text.contains(name), "{name}");
        }
    }

    #[test]
    fn the_budget_is_a_whole_number_of_at_least_one() {
        let budgets = [None, Some(0.5), Some(-3.0), Some(1_500.9)].map(sync_budget);
        assert_eq!(budgets, [5_000.0, 1.0, 1.0, 1_500.0]);
    }
}
