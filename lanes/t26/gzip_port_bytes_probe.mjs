// One row: node's own gunzip reads the bytes that `gzip` of crates/zc-libs/src/codec.rs made.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/gzip_port_bytes_probe.mjs
//
// It writes gzip_port_bytes_probe.out once and refuses where it stands. The probe computes: it
// reads no file and starts nothing.
import { writeFileSync } from "node:fs";
import { gunzipSync } from "node:zlib";

/** The same bytes stand as PORT_BYTES in the test `node_reads_what_gzip_writes`. */
const PORT_BYTES =
  "1f8b08000000000000038d8ed10d42510c4257b903b8142db4fc3d634c5c5f9e13f8d596702838afeb73ae396feb3c" +
  "afd7fb71f09754ad41af304d6d797b5440d788bdae36457b9c758aa56db8168c65efd380971c0f599e9140b9b76db2" +
  "319183749e54ad24b3e3a242a1049144e0e44e28e5b93691d51daec2eb366033a77e253725371272ce7293a5fe02da" +
  "73e7d101010000";

// The text of the test, made here a second time from its rule.
const letters = [];
let state = 1;
for (let at = 0; at < 200; at += 1) {
  state = (Math.imul(state, 1_664_525) + 1_013_904_223) >>> 0;
  letters.push(97 + (state >>> 29));
}
const content = Buffer.concat([Buffer.from("a row of the port, ".repeat(3)), Buffer.from(letters)]);

const answer = gunzipSync(Buffer.from(PORT_BYTES, "hex"));
const row = {
  kind: "port-bytes",
  node: process.versions.node,
  input: PORT_BYTES,
  answer: answer.toString("hex"),
  same: answer.equals(content),
};
writeFileSync(
  new URL("./gzip_port_bytes_probe.out", import.meta.url),
  `${JSON.stringify(row)}\n`,
  { flag: "wx" },
);
console.log(`same ${row.same}, bytes ${answer.length}`);
