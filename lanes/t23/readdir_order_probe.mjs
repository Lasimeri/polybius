// Lane t23 run 18: in which order real NODE (not bun) lists a directory. The probe starts itself
// once per setting of LC_ALL and writes one JSON object per setting:
//   { setting, raw, readdirSync, readdirSyncTypes, readdir, readdirTypes, bytes }
// raw: opendir, the order of the file system; bytes: the names sorted by their bytes.
// The directory is made once and reused; the probe deletes nothing.
// Run: HOME=$PWD/lanes/t23/scratch/home node lanes/t23/readdir_order_probe.mjs
import { execFileSync } from "node:child_process";
import fs from "node:fs";

const DIRECTORY = "/path/to/polybius-dev/target/t23/probe-scratch/readdir-order";
const NAMES = ["B", "a", "Z", "b", "_x", "10", "9"];
if (process.argv[2]) {
  const names = (entries) => entries.map((entry) => entry.name ?? entry);
  const raw = [];
  for await (const entry of await fs.promises.opendir(DIRECTORY)) raw.push(entry.name);
  console.log(JSON.stringify({
    setting: process.argv[2], raw,
    readdirSync: names(fs.readdirSync(DIRECTORY)),
    readdirSyncTypes: names(fs.readdirSync(DIRECTORY, { withFileTypes: true })),
    readdir: names(await fs.promises.readdir(DIRECTORY)),
    readdirTypes: names(await fs.promises.readdir(DIRECTORY, { withFileTypes: true })),
    bytes: [...NAMES].sort((left, right) => Buffer.compare(Buffer.from(left), Buffer.from(right))),
  }));
} else {
  for (const name of NAMES) fs.mkdirSync(`${DIRECTORY}/${name}`, { recursive: true });
  const rows = ["C", "en_US.UTF-8"].map((setting) =>
    execFileSync(process.execPath, [process.argv[1], setting], { env: { HOME: process.env.HOME, LC_ALL: setting }, encoding: "utf8" }));
  fs.writeFileSync("lanes/t23/readdir_order_probe.out", rows.join(""));
  console.log(`${rows.length} rows, node ${process.version}`);
}
