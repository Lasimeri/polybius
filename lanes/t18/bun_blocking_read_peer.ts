// Lane t18, run 47: the other end of the pipes of bun_blocking_read_probe.ts. It stands in the place
// of the program: one thread that reads a request, does what its `op` says, and answers. It never
// uses its event loop. Descriptors, all handed over by the probe:
//   3 requests (read, blocking)      4 answers (write, blocking)
//   5 the child's stdout (read, NOT blocking)   6 the child's stdin (write, blocking)
// Argument `once TEXT`: the helper of the way "a synchronous child": it takes the child's own two
// descriptors (3 requests, write; 4 answers, read), does one exchange and prints the answer.
import "./home_guard.ts";
import { closeSync, readSync, writeSync } from "node:fs";

const chunk = Buffer.alloc(1 << 16);

function writeAll(fd: number, text: string): void {
  const bytes = Buffer.from(text, "latin1");
  let at = 0;
  while (at < bytes.length) at += writeSync(fd, bytes, at, bytes.length - at);
}

function readLine(fd: number): string | null {
  const parts: Buffer[] = [];
  for (;;) {
    const n = readSync(fd, chunk, 0, chunk.length, null);
    if (n === 0) return null;
    parts.push(Buffer.from(chunk.subarray(0, n)));
    if (chunk[n - 1] === 10) return Buffer.concat(parts).toString("latin1").slice(0, -1);
  }
}

/** Reads the child's stdout until `bytes` have come or `ms` have passed; gives what came. */
function drainStdout(bytes: number, ms: number): number {
  const end = performance.now() + ms;
  let seen = 0;
  while (seen < bytes && performance.now() < end) {
    try {
      const n = readSync(5, chunk, 0, chunk.length, null);
      if (n === 0) break;
      seen += n;
    } catch (error) {
      if ((error as { code?: string }).code !== "EAGAIN") throw error;
      Bun.sleepSync(1);
    }
  }
  return seen;
}

function answer(value: unknown): void {
  writeAll(4, `${JSON.stringify(value)}\n`);
}

function serve(): void {
  for (;;) {
    const line = readLine(3);
    if (line === null) return;
    const request = JSON.parse(line);
    switch (request.op) {
      case "echo":
        answer({ v: request.v });
        break;
      case "echo_on_stdin":
        writeAll(6, `${JSON.stringify({ v: request.v })}\n`);
        break;
      case "echo_with_line":
        writeAll(6, "line\n");
        answer({ v: request.v });
        break;
      case "delay":
        Bun.sleepSync(request.ms);
        answer({ v: "late" });
        break;
      case "line_then_delay":
        Bun.sleepSync(request.line_after);
        writeAll(6, "line\n");
        Bun.sleepSync(request.answer_after);
        answer({ v: "late" });
        break;
      case "signal_then_delay":
        Bun.sleepSync(request.signal_after);
        process.kill(request.pid, request.signal);
        Bun.sleepSync(request.answer_after);
        answer({ v: "late" });
        break;
      case "drain_stdout":
        answer({ seen: drainStdout(request.bytes, request.ms) });
        break;
      case "callback": {
        answer({ callback: 1 });
        const nested = readLine(3);
        answer(JSON.parse(nested ?? "null"));
        const result = readLine(3);
        answer({ v: `the callback gave ${JSON.parse(result ?? "null").result}` });
        break;
      }
      case "close":
        closeSync(4);
        return;
    }
  }
}

if (process.argv[2] === "once") {
  writeAll(3, `${JSON.stringify({ op: "echo", v: process.argv[3] })}\n`);
  console.log(readLine(4));
} else {
  try {
    serve();
  } catch (error) {
    // The child is gone (a case that kills it): the peer ends with it.
    if ((error as { code?: string }).code !== "EPIPE") throw error;
  }
}
