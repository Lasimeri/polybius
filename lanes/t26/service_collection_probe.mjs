// Rows of the original for collection.ts, but for exposeOnChannelServer, glue between processes.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/service_collection_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/service_collection_probe.mjs record
//
// A step is [call, channel, name of the instance]; an answer is the instance's name, null for
// undefined, or the error's text.
import { existsSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

await import("../t23/node_ts_hooks.mjs");
const SERVICES = "/path/to/polybius-dev/ref/ZCodium-build/packages/services/src";
const { ServiceCollection } = await import(`${SERVICES}/collection.ts`);
const { createServiceDescriptor } = await import(`${SERVICES}/descriptors.ts`);

const rows = [{ kind: "meta", node: process.version }];
const run = (name, steps) => {
  const collection = new ServiceCollection();
  const answers = steps.map(([call, channel, instance]) => {
    const descriptor = createServiceDescriptor(channel);
    try {
      if (call === "register") return collection.register(descriptor, { name: instance }) === collection ? "the collection" : "another";
      return collection[call](descriptor)?.name ?? null;
    } catch (error) {
      return { error: error.message };
    }
  });
  rows.push({ kind: "steps", name, steps, answers });
};

run("registered", [["register", "git", "a"], ["get", "git"], ["getOptional", "git"]]);
run("unregistered", [["get", "git"], ["getOptional", "git"]]);
const mode = process.argv[2];
if (mode === "small") {
  for (const row of rows.slice(1)) console.log(row.name, JSON.stringify(row.answers));
} else if (mode === "record") {
  run("twice", [["register", "git", "a"], ["get", "git"], ["register", "git", "b"], ["get", "git"], ["getOptional", "git"]]);
  run("two-channels", [["register", "git", "a"], ["register", "file", "b"], ["get", "git"], ["get", "file"], ["get", "hooks"]]);
  run("asked-before-it-is-registered", [["getOptional", "git"], ["register", "git", "a"], ["getOptional", "git"]]);
  run("empty-channel", [["get", ""], ["register", "", "a"], ["get", ""]]);
  run("another-case", [["register", "git", "a"], ["get", "Git"]]);
  const out = fileURLToPath(new URL("./service_collection_probe.out", import.meta.url));
  if (existsSync(out)) {
    console.log("REFUSED: the record stands");
    process.exit(1);
  }
  writeFileSync(out, rows.map((row) => `${JSON.stringify(row)}\n`).join(""));
  console.log("rows", rows.length);
}
