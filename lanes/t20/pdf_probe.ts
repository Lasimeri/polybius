// What the original's Poppler PDF adapter (pdf/index.ts) answers for scripted ExecutionPort
// results. No real pdfinfo or pdftoppm runs: the fake port answers from a script and, for a
// render, writes the scripted page files where pdftoppm would.
// Run: HOME=$PWD/lanes/t20/scratch/home ./x js lanes/t20/pdf_probe.ts (writes lanes/t20/pdf_probe.out)
// Replayed by crates/zc-adapters/src/pdf/index.rs.
// Rows:
//   count <case> -> ok <n|-> | err <code> <message>
//   render <case> -> ok <page:mediaType:text,...> | err <code> <message>
//   call <case> <i> <file> <args joined by space, temp dir as DIR> <timeoutMs>
//   left <case> <entries left in the temp root, or ->
import { existsSync, mkdirSync, readdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
const ROOT = "/path/to/polybius-dev/ref/ZCodium-build";
const { createPopplerPdfDocumentAdapter } = await import(`${ROOT}/apps/zcode-cli/packages/adapters/src/pdf/index.ts`);

const OUT: string[] = [];
const log = (line: string) => { OUT.push(line); };
const TEMP = "/path/to/polybius-dev/Rust-Port/lanes/t20/scratch/pdftmp";
mkdirSync(TEMP, { recursive: true });

type Res = { status?: string; exitCode?: number; stdout?: string; stderr?: string; timedOut?: boolean; cancelled?: boolean; error?: string; write?: string[] };
function result(r: Res) {
  return {
    status: r.status ?? "completed",
    exitCode: r.exitCode,
    stdout: { text: r.stdout ?? "", bytes: 0, truncated: false },
    stderr: { text: r.stderr ?? "", bytes: 0, truncated: false },
    durationMs: 1, timedOut: r.timedOut ?? false, cancelled: r.cancelled ?? false,
    startedAt: "x", completedAt: "x",
    error: r.error === undefined ? undefined : { type: "unknown", message: r.error, cause: "c" },
  };
}

let calls: string[] = [];
function port(script: Res[]) {
  return {
    run: async (req: { command: { file: string; args: string[] }; timeoutMs: number }) => {
      const r = script.shift();
      if (!r) throw new Error("script exhausted");
      const args = req.command.args;
      let dir = "";
      if (req.command.file === "pdftoppm" && args.length > 1) dir = dirname(args[args.length - 1]);
      calls.push(`${req.command.file}\t${args.join(" ").replaceAll(dir || "\u0000", "DIR")}\t${req.timeoutMs}`);
      for (const name of r.write ?? []) writeFileSync(join(dir, name), `data:${name}`);
      return result(r);
    },
  };
}

const ok: Res = { exitCode: 0, stderr: "pdftoppm version 24.02.0\n" };
const FILE = "/docs/a b.pdf";
function flush(name: string) {
  calls.forEach((c, i) => log(`call\t${name}\t${i}\t${c}`));
  calls = [];
  const left = readdirSync(TEMP);
  log(`left\t${name}\t${left.length ? left.join(",") : "-"}`);
}
function errRow(e: unknown) {
  // A newline of a message is printed as the two characters \n.
  return `err\t${(e as { code?: string }).code ?? "-"}\t${(e as Error).message.replaceAll("\n", "\\n")}`;
}

const counts: [string, Res, boolean][] = [
  ["plain", { exitCode: 0, stdout: "Title: x\nPages:          12\nEncrypted: no\n" }, false],
  ["zero", { exitCode: 0, stdout: "Pages: 0\n" }, false],
  ["crlf", { exitCode: 0, stdout: "Pages:\t7\r\nX: y\r\n" }, false],
  ["lower", { exitCode: 0, stdout: "pages: 3\n" }, false],
  ["no-space", { exitCode: 0, stdout: "Pages:3\n" }, false],
  ["trailing", { exitCode: 0, stdout: "Pages: 3 x\n" }, false],
  ["newline-gap", { exitCode: 0, stdout: "Pages:\n\n9\n" }, false],
  ["huge", { exitCode: 0, stdout: "Pages: 99999999999999999999\n" }, false],
  ["missing", { exitCode: 0, stdout: "Title: x\n" }, false],
  ["exit1", { exitCode: 1, stdout: "Pages: 3\n" }, false],
  ["failed", { status: "failed", exitCode: 0, stdout: "Pages: 3\n" }, false],
  ["cancelled", { status: "cancelled", cancelled: true }, false],
  ["aborted", { exitCode: 0, stdout: "Pages: 3\n" }, true],
];
for (const [name, r, abort] of counts) {
  const adapter = createPopplerPdfDocumentAdapter({ executionPort: port([r]) as never, tempRoot: TEMP });
  const ac = new AbortController();
  if (abort) ac.abort();
  let row: string;
  try {
    const n = await adapter.getPageCount({ filePath: FILE, trace: {} as never }, abort ? { signal: ac.signal } : undefined);
    row = `ok\t${n ?? "-"}`;
  } catch (e) { row = errRow(e); }
  log(`count\t${name}\t${row}`);
  flush(name);
}

const renders: [string, Res[], number, number, string?][] = [
  ["avail-cancelled", [{ status: "cancelled", cancelled: true }], 1, 1],
  ["avail-timeout", [{ status: "timed_out", timedOut: true }], 1, 1],
  ["avail-127", [{ status: "failed", exitCode: 127, stderr: "not found", error: "spawn failed" }], 1, 1],
  ["avail-spawn", [{ status: "spawn_error", error: "ENOENT" }], 1, 1],
  ["avail-exit1-stderr", [{ status: "failed", exitCode: 1, stderr: "usage" }, { exitCode: 0, write: ["page-1.jpg"] }], 1, 1],
  ["avail-exit1-silent", [{ status: "failed", exitCode: 1 }], 1, 1],
  ["pages", [ok, { exitCode: 0, write: ["page-10.jpg", "page-02.jpg", "page-1.jpg", "other.txt", "page-0.jpg", "page-3.JPG", "x-4.jpeg"] }], 1, 10],
  ["no-pages", [ok, { exitCode: 0, write: ["readme.txt"] }], 1, 1],
  ["password", [ok, { status: "failed", exitCode: 1, stderr: "Command Line Error: Incorrect password\n" }], 1, 1],
  ["range-zero", [ok, { status: "failed", exitCode: 99, stderr: "Wrong page range given: the first page (1) can not be after the last page (0).\n" }], 1, 1],
  ["range-one", [ok, { status: "failed", exitCode: 99, stderr: "Wrong page range given: the first page (4) can not be after the last page (1).\n" }], 4, 4],
  ["range-many", [ok, { status: "failed", exitCode: 99, stderr: "Wrong page range given: the first page (40) can not be after the last page (35).\n" }], 40, 45],
  ["range-small", [ok, { status: "failed", exitCode: 99, stderr: "Wrong page range given: the first page (9) can not be after the last page (5).\n" }], 9, 12],
  ["io-input", [ok, { status: "failed", exitCode: 1, stderr: `I/O Error: Couldn't open file '${FILE}': No such file or directory.\n` }], 1, 1],
  ["io-other", [ok, { status: "failed", exitCode: 1, stderr: "I/O Error: Couldn't open file 'other.pdf'.\n" }], 1, 1],
  ["permission", [ok, { status: "failed", exitCode: 1, stderr: "Permission Error: Couldn't open file\n" }], 1, 1],
  ["io-with-internal", [ok, { status: "failed", exitCode: 1, stderr: `I/O Error: Couldn't open file '${FILE}'\nInternal Error (3): boom\n` }], 1, 1],
  ["damaged", [ok, { status: "failed", exitCode: 1, stderr: "Syntax Warning: object is DAMAGED\n" }], 1, 1],
  ["trailer", [ok, { status: "failed", exitCode: 1, stderr: "Syntax Error (12): Couldn't find trailer dictionary\n" }], 1, 1],
  ["xref", [ok, { status: "failed", exitCode: 1, stderr: "Syntax Error: Couldn't read xref table\n" }], 1, 1],
  ["generic", [ok, { status: "failed", exitCode: 3, stderr: "  weird  \n", stdout: "out", error: "exit 3" }], 1, 1],
  ["generic-empty", [ok, { status: "failed", exitCode: 3, stderr: "   " }], 1, 1],
  ["render-cancelled", [ok, { status: "cancelled", cancelled: true, stderr: "password" }], 1, 1],
  ["render-timeout", [ok, { status: "timed_out", timedOut: true }], 1, 1],
  ["render-timedout-flag", [ok, { status: "completed", exitCode: 0, timedOut: true }], 1, 1],
  ["bad-temp-root", [ok], 1, 1, "/path/to/polybius-dev/Rust-Port/lanes/t20/scratch/pdftmp-missing/x"],
];
for (const [name, script, first, last, tempRoot] of renders) {
  const adapter = createPopplerPdfDocumentAdapter({ executionPort: port(script) as never, tempRoot: tempRoot ?? TEMP });
  let row: string;
  try {
    const pages = await adapter.renderPages({ filePath: FILE, trace: {} as never, firstPage: first, lastPage: last });
    row = `ok\t${pages.map((p: { pageNumber: number; mediaType: string; data: Uint8Array }) => `${p.pageNumber}:${p.mediaType}:${Buffer.from(p.data).toString()}`).join(",")}`;
  } catch (e) { row = errRow(e); }
  log(`render\t${name}\t${first}\t${last}\t${row}`);
  flush(name);
}

// Availability is cached after success only.
{
  const adapter = createPopplerPdfDocumentAdapter({
    executionPort: port([
      { status: "failed", exitCode: 127 },
      ok, { exitCode: 0, write: ["page-1.jpg"] },
      { exitCode: 0, write: ["page-2.jpg"] },
    ]) as never,
    tempRoot: TEMP,
  });
  for (let i = 0; i < 3; i++) {
    let row: string;
    try {
      const pages = await adapter.renderPages({ filePath: FILE, trace: {} as never, firstPage: 1, lastPage: 2 });
      row = `ok\t${pages.map((p: { pageNumber: number }) => p.pageNumber).join(",")}`;
    } catch (e) { row = errRow(e); }
    log(`render\tcache-${i}\t1\t2\t${row}`);
  }
  flush("cache");
}
writeFileSync("/path/to/polybius-dev/Rust-Port/lanes/t20/pdf_probe.out", OUT.join("\n") + "\n");
console.log(`wrote ${OUT.length} lines; temp root exists: ${existsSync(TEMP)}`);
