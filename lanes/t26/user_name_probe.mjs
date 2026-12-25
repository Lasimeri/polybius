// The form of node's `os.userInfo().username` for crates/zc-libs/src/node_os.rs.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/user_name_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/user_name_probe.mjs record
//
// No row holds the name: the row says whether node answered one.
import { existsSync, writeFileSync } from "node:fs";
import os from "node:os";

const { username, uid } = os.userInfo();
const rows = [
  { kind: "meta", node: process.version },
  {
    kind: "user-name",
    type: typeof username,
    answered: username !== "",
    "of the effective user": uid === process.geteuid(),
  },
];
const text = `${rows.map((entry) => JSON.stringify(entry)).join("\n")}\n`;
if (process.argv[2] === "record") {
  const record = new URL("./user_name_probe.out", import.meta.url);
  if (existsSync(record)) throw new Error("the record stands and is not rewritten");
  writeFileSync(record, text);
  console.log(`rows ${rows.length}, the name in a row: ${text.includes(JSON.stringify(username))}`);
} else {
  process.stdout.write(text);
}
