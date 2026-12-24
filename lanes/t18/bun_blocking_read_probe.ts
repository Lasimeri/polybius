// Lane t18, run 47: can JavaScript under `bun` ask another process and WAIT for the answer?
//
//   HOME=$PWD/lanes/t18/scratch/home ./x js lanes/t18/bun_blocking_read_probe.ts one CASE
//   HOME=$PWD/lanes/t18/scratch/home ./x js lanes/t18/bun_blocking_read_probe.ts all
//
// `one` runs one case and prints its rows; `all` runs every case and writes the record
// bun_blocking_read_probe.out, once: it refuses when the record exists.
// Three processes a case: this script, the peer (bun_blocking_read_peer.ts, in the place of the
// program) and the child under study (this script with the argument `child`). The child holds four
// pipes made by mkfifo: 0 and 1 for its event loop, 3 (requests) and 4 (answers) for blocking calls.
// THE RECORD HOLDS: one JSON object a line, the version of bun in each, for each way of asking the
// count of calls and min, median, p95 and max in microseconds. IT NEVER HOLDS: a path, a process
// id, a unit above U+007E. No package is loaded: only what bun itself brings.
import "./home_guard.ts";
import { spawn, spawnSync } from "node:child_process";
import { closeSync, constants, existsSync, mkdirSync, openSync, readFileSync, readSync, writeFileSync, writeSync } from "node:fs";
import vm from "node:vm";
import { isMainThread, Worker, workerData } from "node:worker_threads";

const PEER = `${import.meta.dir}/bun_blocking_read_peer.ts`;
const RECORD = `${import.meta.dir}/bun_blocking_read_probe.out`;
const SCRATCH = "/path/to/polybius-dev/target/t18/probe-scratch/bun_blocking_read";
const CASES = [
  "descriptors", "timers", "promises", "abort_unanswered", "abort_answered", "mixed", "stdout_before_block",
  "signal_with_handler", "signal_without_handler", "end_of_pipe", "vm_context", "callback", "worker_goes_on", "ways",
];

type Row = Record<string, unknown>;

// ---------------------------------------------------------------- the child's blocking exchange

const chunk = Buffer.alloc(1 << 16);

function send(request: Row): void {
  const bytes = Buffer.from(`${JSON.stringify(request)}\n`, "latin1");
  let at = 0;
  while (at < bytes.length) at += writeSync(3, bytes, at, bytes.length - at);
}

function receiveText(): string {
  const parts: Buffer[] = [];
  for (;;) {
    const n = readSync(4, chunk, 0, chunk.length, null);
    if (n === 0) throw new Error("end of the pipe");
    if (chunk[n - 1] === 10 && parts.length === 0) return chunk.toString("latin1", 0, n - 1);
    parts.push(Buffer.from(chunk.subarray(0, n)));
    if (chunk[n - 1] === 10) return Buffer.concat(parts).toString("latin1").slice(0, -1);
  }
}

function ask(request: Row): any {
  send(request);
  return JSON.parse(receiveText());
}

const sleep = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));
const turn = () => new Promise<void>((resolve) => setImmediate(resolve));

function nonBlocking(fd: number): boolean {
  const flags = /flags:\s*([0-7]+)/.exec(readFileSync(`/proc/self/fdinfo/${fd}`, "latin1"))![1];
  return (parseInt(flags, 8) & constants.O_NONBLOCK) !== 0;
}

function outcome(run: () => unknown): Row {
  try {
    return { value: run() };
  } catch (error) {
    const e = error as { name?: string; message?: string; code?: string };
    return { error: { name: e.name, code: e.code, message: e.message } };
  }
}

/** Lines that the event loop reads from stdin. */
const stdin = { lines: 0, waiting: [] as ((line: string) => void)[], text: "" };
function listenToStdin(): void {
  process.stdin.on("data", (data: Buffer) => {
    stdin.text += data.toString("latin1");
    for (let end = stdin.text.indexOf("\n"); end >= 0; end = stdin.text.indexOf("\n")) {
      const line = stdin.text.slice(0, end);
      stdin.text = stdin.text.slice(end + 1);
      stdin.lines += 1;
      stdin.waiting.shift()?.(line);
    }
  });
}
const nextLine = () => new Promise<string>((resolve) => stdin.waiting.push(resolve));

// ---------------------------------------------------------------- the ways of asking

function spread(samples: number[]): Row {
  const s = [...samples].sort((a, b) => a - b);
  const at = (q: number) => Math.round(s[Math.min(s.length - 1, Math.floor(q * s.length))] * 10) / 10;
  return { calls: s.length, min_us: at(0), median_us: at(0.5), p95_us: at(0.95), max_us: at(1) };
}

/** The other thread of the two ways with a worker: it owns the exchange, the asking thread sleeps. */
function workerMain(): void {
  const { kind, shared } = workerData as { kind: string; shared: SharedArrayBuffer };
  const control = new Int32Array(shared, 0, 4);
  const bytes = new Uint8Array(shared, 16);
  if (kind === "ticks") {
    setInterval(() => Atomics.add(control, 0, 1), 5);
    return;
  }
  const exchange = (line: string) => {
    writeSync(3, line);
    const text = Buffer.from(receiveText(), "latin1");
    bytes.set(text);
    Atomics.store(control, 1, text.length);
    Atomics.store(control, 0, 2);
    Atomics.notify(control, 0);
  };
  Atomics.store(control, 3, 1);
  Atomics.notify(control, 3);
  if (kind === "message") {
    require("node:worker_threads").parentPort.on("message", exchange);
    return;
  }
  for (;;) {
    Atomics.wait(control, 2, 0);
    Atomics.store(control, 2, 0);
    exchange(Buffer.from(bytes.slice(0, Atomics.load(control, 1))).toString("latin1"));
  }
}

function startWorker(kind: string) {
  const shared = new SharedArrayBuffer(16 + 65536);
  const worker = new Worker(import.meta.path, { workerData: { kind, shared } });
  const control = new Int32Array(shared, 0, 4);
  const bytes = new Uint8Array(shared, 16);
  const askThrough = (text: string): string => {
    const line = `${JSON.stringify({ op: "echo", v: text })}\n`;
    Atomics.store(control, 0, 0);
    if (kind === "message") worker.postMessage(line);
    else {
      const out = Buffer.from(line, "latin1");
      bytes.set(out);
      Atomics.store(control, 1, out.length);
      Atomics.store(control, 2, 1);
      Atomics.notify(control, 2);
    }
    if (Atomics.wait(control, 0, 0, 5000) === "timed-out") throw new Error("the worker did not answer in 5 s");
    return JSON.parse(Buffer.from(bytes.slice(0, Atomics.load(control, 1))).toString("latin1")).v;
  };
  return { worker, control, askThrough };
}

async function ways(): Promise<Row[]> {
  const { dlopen, ptr } = await import("bun:ffi");
  const libc = dlopen("libc.so.6", {
    poll: { args: ["ptr", "u64", "i32"], returns: "i32" },
    read: { args: ["i32", "ptr", "u64"], returns: "i64_fast" },
  }).symbols;
  const pollfd = new Int32Array([4, 1]);
  const rows: Row[] = [];
  const quiet = performance.now();
  const polled = libc.poll(ptr(pollfd), 1, 50);
  rows.push({ way: "ffi_poll_read", nothing_there: { poll_gave: polled, waited_at_least_50_ms: performance.now() - quiet >= 49 } });

  listenToStdin();
  const message = startWorker("message");
  const atomics = startWorker("atomics");
  for (const w of [message, atomics]) Atomics.wait(w.control, 3, 0, 5000);

  const text = "x".repeat(100);
  const large = (n: number) => { const v = "y".repeat(n); return () => ask({ op: "echo", v }).v === v; };
  const list: { way: string; perRound: number; run: () => boolean | Promise<boolean> }[] = [
    { way: "read_sync", perRound: 200, run: () => ask({ op: "echo", v: text }).v === text },
    { way: "read_sync_64_kib", perRound: 40, run: large(65536) },
    { way: "read_sync_1_mib", perRound: 40, run: large(1 << 20) },
    {
      way: "ffi_poll_read", perRound: 200, run: () => {
        send({ op: "echo", v: text });
        pollfd[1] = 1;
        if (libc.poll(ptr(pollfd), 1, 5000) !== 1) throw new Error("poll gave no descriptor");
        const n = Number(libc.read(4, ptr(chunk), chunk.length));
        return JSON.parse(chunk.toString("latin1", 0, n)).v === text;
      },
    },
    { way: "worker_by_message", perRound: 200, run: () => message.askThrough(text) === text },
    { way: "worker_by_atomics", perRound: 200, run: () => atomics.askThrough(text) === text },
    {
      way: "sync_child_bun", perRound: 40, run: () => {
        const child = spawnSync(process.execPath, [PEER, "once", text], { stdio: ["ignore", "pipe", "ignore", 3, 4] });
        return JSON.parse(child.stdout.toString("latin1")).v === text;
      },
    },
    { way: "sync_child_cat_without_the_peer", perRound: 40, run: () => Bun.spawnSync(["cat"], { stdin: Buffer.from(text) }).stdout.toString() === text },
    {
      way: "promise_over_stdin", perRound: 200, run: async () => {
        const line = nextLine();
        send({ op: "echo_on_stdin", v: text });
        return JSON.parse(await line).v === text;
      },
    },
  ];
  const samples = new Map(list.map((l) => [l.way, [] as number[]]));
  const wrong = new Map(list.map((l) => [l.way, 0]));
  for (let round = 0; round < 6; round += 1) {
    for (const { way, perRound, run } of list) {
      for (let i = 0; i < perRound; i += 1) {
        const start = Bun.nanoseconds();
        const given = run();
        const right = given instanceof Promise ? await given : given;
        const us = (Bun.nanoseconds() - start) / 1000;
        if (!right) wrong.set(way, wrong.get(way)! + 1);
        // The first round warms up and is not counted.
        if (round > 0) samples.get(way)!.push(us);
      }
    }
  }
  for (const { way } of list) rows.push({ way, rounds: 5, wrong_answers: wrong.get(way), ...spread(samples.get(way)!) });
  return rows;
}

// ---------------------------------------------------------------- the cases, run in the child

async function runCase(name: string): Promise<Row[]> {
  const log: string[] = [];
  switch (name) {
    case "descriptors": {
      const flags = () => ({ stdin: nonBlocking(0), stdout: nonBlocking(1), requests: nonBlocking(3), answers: nonBlocking(4) });
      const handed = flags();
      listenToStdin();
      process.stdout.write("a");
      await sleep(50);
      const inUse = flags();
      const own = Bun.spawn(["sleep", "1"], { stdio: ["ignore", "ignore", "ignore", "pipe"] });
      const fd = own.stdio[3] as unknown as number;
      const parentEnd = { non_blocking: nonBlocking(fd), read_with_nothing_there: outcome(() => readSync(fd, chunk, 0, 10, null)) };
      const seen = Bun.spawnSync(["grep", "flags", "/proc/self/fdinfo/3"], { stdio: ["ignore", "pipe", "ignore", "pipe"] });
      const childEnd = /flags:\s*([0-7]+)/.exec(seen.stdout.toString())?.[1];
      return [
        { non_blocking_as_handed: handed, non_blocking_with_event_loop_on_stdin_and_stdout: inUse },
        { pipe_made_by_bun_spawn: { parent_end: parentEnd, child_end_non_blocking: childEnd === undefined ? null : (parseInt(childEnd, 8) & constants.O_NONBLOCK) !== 0 } },
      ];
    }
    case "timers": {
      setTimeout(() => log.push("timeout"), 10);
      const interval = setInterval(() => log.push("interval"), 10);
      const start = performance.now();
      ask({ op: "delay", ms: 100 });
      const waited = Math.round(performance.now() - start);
      log.push("returned");
      const before = log.indexOf("returned");
      await turn();
      const first = log.slice(before + 1);
      await sleep(35);
      clearInterval(interval);
      return [{ blocked_ms: waited, ran_before_the_return: before, ran_in_the_first_turn_after: first, order: log.slice(0, 6) }];
    }
    case "promises": {
      listenToStdin();
      await sleep(20);
      const line = nextLine().then(() => log.push("promise of a line that came during the block"));
      Promise.resolve().then(() => log.push("settled promise"));
      queueMicrotask(() => log.push("microtask"));
      process.nextTick(() => log.push("next tick"));
      setImmediate(() => log.push("immediate"));
      ask({ op: "line_then_delay", line_after: 20, answer_after: 80 });
      log.push("returned");
      await line;
      await turn();
      return [{ order: log }];
    }
    case "abort_unanswered":
    case "abort_answered": {
      // The program tells the child of the abort on stdin after 20 ms. Unanswered: the blocking call
      // gets its answer 200 ms later. Answered: the program answers the blocking call at once.
      listenToStdin();
      await sleep(20);
      const controller = new AbortController();
      controller.signal.addEventListener("abort", () => log.push("abort heard"));
      const told = nextLine().then(() => controller.abort());
      const start = performance.now();
      ask({ op: "line_then_delay", line_after: 20, answer_after: name === "abort_answered" ? 0 : 200 });
      const waited = performance.now() - start;
      log.push(controller.signal.aborted ? "returned, aborted" : "returned, not aborted");
      await told;
      return [{ blocked_ms: Math.round(waited), order: log }];
    }
    case "mixed": {
      listenToStdin();
      await sleep(20);
      let right = 0;
      for (let i = 0; i < 300; i += 1) right += Number(ask({ op: "echo_with_line", v: i }).v === i);
      const without = { calls: 300, right, lines_handled_when_the_last_call_returned: stdin.lines };
      await sleep(50);
      const later = stdin.lines;
      right = 0;
      for (let i = 0; i < 300; i += 1) {
        right += Number(ask({ op: "echo_with_line", v: i }).v === i);
        await turn();
      }
      const during = stdin.lines - later;
      await sleep(50);
      return [
        { calls_without_a_turn_between: { ...without, lines_handled_50_ms_later: later } },
        { calls_with_a_turn_between: { calls: 300, right, lines_handled_when_the_last_call_returned_more_than_100: during > 100, lines_handled_50_ms_later: stdin.lines - later } },
      ];
    }
    case "stdout_before_block": {
      const rows: Row[] = [];
      const writers: [string, (s: string) => void][] = [
        ["fs.writeSync(1)", (s) => { let at = 0; while (at < s.length) at += writeSync(1, s.slice(at), null, "latin1"); }],
        ["process.stdout.write", (s) => { process.stdout.write(s); }],
      ];
      for (const [writer, write] of writers) {
        for (const bytes of [100, 400000]) {
          send({ op: "drain_stdout", bytes, ms: 500 });
          const threw = outcome(() => write("z".repeat(bytes))).error;
          const { seen } = JSON.parse(receiveText());
          rows.push({ writer, bytes, threw: threw ?? null, all_seen_while_the_child_was_blocked: seen === bytes, some_missing: seen < bytes });
          await sleep(20);
          if (seen < bytes) ask({ op: "drain_stdout", bytes: bytes - seen, ms: 500 });
        }
      }
      return rows;
    }
    case "signal_with_handler": {
      process.on("SIGTERM", () => log.push("handler"));
      const start = performance.now();
      const given = outcome(() => ask({ op: "signal_then_delay", pid: process.pid, signal: "SIGTERM", signal_after: 20, answer_after: 100 }));
      const waited = performance.now() - start;
      log.push("returned");
      await sleep(20);
      return [{ given, waited_for_the_answer: waited >= 100, order: log }];
    }
    case "signal_without_handler":
      ask({ op: "signal_then_delay", pid: process.pid, signal: "SIGTERM", signal_after: 20, answer_after: 100 });
      return [{ given: "the call returned: the signal did not end the process" }];
    case "end_of_pipe":
      return [{ given: outcome(() => ask({ op: "close" })) }];
    case "vm_context": {
      const context = vm.createContext({ ask, log });
      const plain = outcome(() => vm.runInContext("ask({ op: 'echo', v: 'from the context' }).v", context));
      const start = performance.now();
      const bounded = outcome(() => vm.runInContext("const late = ask({ op: 'delay', ms: 200 }).v; log.push('went on'); late", context, { timeout: 50 }));
      const waited = performance.now() - start;
      const next = outcome(() => ask({ op: "echo", v: "the next call" }));
      const promised = await vm.runInContext("(async () => { const a = ask({ op: 'echo', v: 1 }).v; await null; return a + ask({ op: 'echo', v: 2 }).v; })()", context);
      return [{ plain, with_timeout_50_ms_and_an_answer_after_200: { ...bounded, waited_for_the_answer: waited >= 190, went_on: log.length === 1 }, next, inside_an_async_function: promised }];
    }
    case "callback": {
      const first = ask({ op: "callback" });
      const nested = ask({ v: "nested" });
      send({ result: `${nested.v} call answered` });
      return [{ first, final: JSON.parse(receiveText()) }];
    }
    case "worker_goes_on": {
      const { control } = startWorker("ticks");
      await sleep(100);
      const before = Atomics.load(control, 0);
      ask({ op: "delay", ms: 100 });
      const ticks = Atomics.load(control, 0) - before;
      return [{ timer_of_a_worker_every_5_ms_ran_while_the_main_thread_was_blocked_100_ms: ticks > 5 }];
    }
    case "ways":
      return ways();
  }
  throw new Error(`no such case: ${name}`);
}

// ---------------------------------------------------------------- this script as the parent

/** Opens both ends of a pipe that mkfifo made, neither blocking the open. */
function openPipe(name: string, readFlags = 0): { read: number; write: number } {
  const path = `${SCRATCH}/${name}`;
  if (!existsSync(path)) spawnSync("mkfifo", [path]);
  const hold = openSync(path, constants.O_RDWR);
  const read = openSync(path, constants.O_RDONLY | readFlags);
  const write = openSync(path, constants.O_WRONLY);
  closeSync(hold);
  return { read, write };
}

async function parent(name: string): Promise<Row[]> {
  const requests = openPipe("requests");
  const answers = openPipe("answers");
  const out = openPipe("stdout", constants.O_NONBLOCK);
  const into = openPipe("stdin");
  const result = `${SCRATCH}/rows.jsonl`;
  writeFileSync(result, "");
  const errors = openSync(`${SCRATCH}/stderr.txt`, "w");
  const peer = spawn(process.execPath, [PEER], { stdio: ["ignore", "ignore", errors, requests.read, answers.write, out.read, into.write] });
  const child = spawn(process.execPath, [import.meta.path, "child", name], { stdio: [into.read, out.write, errors, requests.write, answers.read] });
  for (const p of [requests, answers, out, into]) { closeSync(p.read); closeSync(p.write); }
  let hung = false;
  const guard = setTimeout(() => { hung = true; child.kill("SIGKILL"); peer.kill("SIGKILL"); }, 90000);
  const ended = (p: typeof child) => new Promise<Row>((resolve) => p.on("exit", (status, signal) => resolve({ status, signal })));
  const [childEnd, peerEnd] = await Promise.all([ended(child), ended(peer)]);
  clearTimeout(guard);
  closeSync(errors);
  const rows = readFileSync(result, "latin1").split("\n").filter(Boolean).map((line) => JSON.parse(line) as Row);
  const stderr = readFileSync(`${SCRATCH}/stderr.txt`, "latin1").replaceAll(import.meta.dir, "LANE").replaceAll(SCRATCH, "SCRATCH").slice(0, 600);
  return [
    ...rows.map((row) => ({ case: name, bun: Bun.version, ...row })),
    { case: name, bun: Bun.version, end: { child: childEnd, peer: peerEnd, hung, stderr } },
  ];
}

const ascii = (text: string) => text.replace(/[\u007f-\uffff]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, "0")}`);

async function main(): Promise<void> {
  const [mode, name] = process.argv.slice(2);
  if (mode === "child") {
    const rows = await runCase(name);
    writeFileSync(`${SCRATCH}/rows.jsonl`, rows.map((row) => `${ascii(JSON.stringify(row))}\n`).join(""));
    process.exit(0);
  }
  mkdirSync(SCRATCH, { recursive: true });
  if (mode === "one") {
    for (const row of await parent(name)) console.log(ascii(JSON.stringify(row)));
    return;
  }
  if (mode !== "all") throw new Error("say `one CASE` or `all`");
  if (existsSync(RECORD)) throw new Error("the record exists and is taken once");
  const rows: Row[] = [];
  for (const each of CASES) rows.push(...(await parent(each)));
  const text = rows.map((row) => `${ascii(JSON.stringify(row))}\n`).join("");
  if (/[^\x0a\x20-\x7e]|\/media\/|\/home\/|\\ud[89a-f]/i.test(text)) throw new Error("the record would hold a path or a unit that it must not hold");
  writeFileSync(RECORD, text);
  const bad = rows.filter((row) => (row.end as Row | undefined)?.hung).length;
  console.log(`${rows.length} rows, ${CASES.length} cases, ${bad} hung`);
}

if (isMainThread) await main();
else workerMain();
