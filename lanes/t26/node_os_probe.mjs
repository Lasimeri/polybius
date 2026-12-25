// The form of node's `os.platform`, `os.arch` and `os.release` for crates/zc-libs/src/node_os.rs.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/node_os_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/node_os_probe.mjs record
//
// No row holds an answer: a row says which pattern the answer matches and what it equals.
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import os from "node:os";

const row = (name, pattern, equals) => {
  const answer = os[name]();
  return { kind: name, type: typeof answer, pattern, matches: new RegExp(pattern).test(answer), equals };
};
const kernel = readFileSync("/proc/sys/kernel/osrelease", "utf8");
const rows = [
  { kind: "meta", node: process.version },
  row("platform", "^(aix|darwin|freebsd|linux|openbsd|sunos|win32)$", {
    "process.platform": os.platform() === process.platform,
  }),
  row("arch", "^(arm|arm64|ia32|loong64|mips|mipsel|ppc64|riscv64|s390x|x64)$", {
    "process.arch": os.arch() === process.arch,
  }),
  row("release", "^[0-9]+\\.[0-9]+\\.[0-9]+[ -~]*$", {
    "the kernel's file without its line end": os.release() === kernel.replace(/\n$/, ""),
  }),
];
const text = `${rows.map((entry) => JSON.stringify(entry)).join("\n")}\n`;
if (process.argv[2] === "record") {
  const record = new URL("./node_os_probe.out", import.meta.url);
  if (existsSync(record)) throw new Error("the record stands and is not rewritten");
  writeFileSync(record, text);
  console.log(`rows ${rows.length}, the release in a row: ${text.includes(os.release())}`);
} else {
  process.stdout.write(text);
}
