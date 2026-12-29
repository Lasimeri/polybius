// Rows of node's own gzip and gunzip, for crates/zc-libs/src/codec.rs.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/gzip_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/gzip_probe.mjs record
//
// `small` prints the fields of a few cases and writes nothing. `record` writes gzip_probe.out once
// and refuses where it stands. The probe computes: it reads no file and starts nothing.
import { writeFileSync } from "node:fs";
import { promisify } from "node:util";
import * as zlib from "node:zlib";

const gzip = promisify(zlib.gzip);
const gunzip = promisify(zlib.gunzip);
const rows = [];

const u16 = (value) => Buffer.from([value & 255, (value >> 8) & 255]);
const u32 = (value) => {
  const bytes = Buffer.alloc(4);
  bytes.writeUInt32LE(value >>> 0);
  return bytes;
};

/** A member built by hand, so that every part of it can be damaged alone. */
function member(content, change = {}) {
  const flags = change.flags ?? 0;
  const head = [
    Buffer.from(change.magic ?? [0x1f, 0x8b]),
    Buffer.from([change.method ?? 8, flags, 1, 2, 3, 4, change.xfl ?? 0, change.os ?? 3]),
  ];
  if (flags & 4) head.push(u16(5), Buffer.from("extra"));
  if (flags & 8) head.push(Buffer.from("name\0"));
  if (flags & 16) head.push(Buffer.from("note\0"));
  if (flags & 2) {
    const sum = zlib.crc32(Buffer.concat(head)) & 0xffff;
    head.push(u16(change.headerSum === undefined ? sum : sum ^ change.headerSum));
  }
  return Buffer.concat([
    ...head,
    change.deflated ?? zlib.deflateRawSync(content, change.options),
    u32(change.crc ?? zlib.crc32(content)),
    u32(change.size ?? content.length),
  ]);
}

async function unpack(name, input, max) {
  const row = { kind: "gunzip", name, input: input.toString("hex"), max };
  try {
    const answer = await gunzip(input, { maxOutputLength: max });
    row.length = answer.length;
    row.crc = zlib.crc32(answer);
    if (answer.length <= 200) row.answer = answer.toString("hex");
  } catch (error) {
    row.code = error.code;
    row.error = error.message;
  }
  rows.push(row);
}

const LIMIT = 1_000_000;
const text = Buffer.from("a row of node, a row of node, a row of the port");
const second = Buffer.from("the second member");
const none = Buffer.alloc(0);

async function small() {
  await unpack("plain", member(text), LIMIT);
  await unpack("reserved-flag", member(text, { flags: 0x20 }), LIMIT);
  await unpack("limit-under", member(text), text.length - 1);
}

async function all() {
  for (const [name, content] of [
    ["empty", none],
    ["one", Buffer.from("a")],
    ["text", text],
  ]) {
    const packed = await gzip(content);
    rows.push({
      kind: "gzip",
      name,
      content: content.toString("hex"),
      head: packed.subarray(0, 10).toString("hex"),
      tail: packed.subarray(-8).toString("hex"),
    });
    await unpack(`node-${name}`, packed, LIMIT);
  }

  const whole = member(text);
  for (let length = 0; length < whole.length; length += 1) {
    await unpack(`cut-${length}`, whole.subarray(0, length), LIMIT);
  }
  await unpack("plain", whole, LIMIT);
  await unpack("other-xfl-and-os", member(text, { xfl: 2, os: 255 }), LIMIT);

  for (const [name, flags] of [
    ["text-flag", 1],
    ["header-sum", 2],
    ["extra", 4],
    ["name", 8],
    ["comment", 16],
    ["every-flag", 31],
  ]) {
    await unpack(name, member(text, { flags }), LIMIT);
  }
  const flagged = member(second, { flags: 31 });
  for (let length = 10; length < 32; length += 1) {
    await unpack(`cut-flags-${length}`, flagged.subarray(0, length), LIMIT);
  }
  await unpack("header-sum-wrong", member(text, { flags: 2, headerSum: 1 }), LIMIT);
  for (const flags of [0x20, 0x40, 0x80, 0xff]) {
    await unpack(`reserved-flag-${flags}`, member(text, { flags }), LIMIT);
  }
  await unpack("method-7", member(text, { method: 7 }), LIMIT);
  await unpack("method-7-and-reserved", member(text, { method: 7, flags: 0x20 }), LIMIT);
  await unpack("magic-first", member(text, { magic: [0x1e, 0x8b] }), LIMIT);
  await unpack("magic-second", member(text, { magic: [0x1f, 0x8c] }), LIMIT);
  await unpack("zlib-form", zlib.deflateSync(text), LIMIT);
  await unpack("raw-form", zlib.deflateRawSync(text), LIMIT);
  await unpack("plain-text", text, LIMIT);

  await unpack("crc-wrong", member(text, { crc: 1 }), LIMIT);
  await unpack("size-wrong", member(text, { size: 1 }), LIMIT);
  await unpack("size-huge", member(text, { size: 0xffffffff }), LIMIT);
  await unpack("both-wrong", member(text, { crc: 1, size: 1 }), LIMIT);

  await unpack("stored", member(text, { options: { level: 0 } }), LIMIT);
  await unpack("fixed", member(text, { options: { strategy: zlib.constants.Z_FIXED } }), LIMIT);
  const wide = Buffer.from(Array.from({ length: 4000 }, (_, at) => (at * at) % 97));
  await unpack("dynamic", member(wide), LIMIT);
  await unpack("block-type-3", member(text, { deflated: Buffer.from([0x07]) }), LIMIT);
  await unpack("stored-length", member(text, { deflated: Buffer.from([1, 5, 0, 5, 0]) }), LIMIT);
  await unpack("distance", member(text, { deflated: Buffer.from([0x4b, 0x04, 0x62, 0]) }), LIMIT);

  for (const [name, tail] of [
    ["zero", Buffer.from([0])],
    ["zeros", Buffer.alloc(600)],
    ["one-byte", Buffer.from([7])],
    ["magic-byte", Buffer.from([0x1f])],
    ["magic", Buffer.from([0x1f, 0x8b])],
    ["text", Buffer.from("no member at all")],
    ["zero-then-text", Buffer.from("\0no member at all")],
    ["member", member(second)],
    ["member-empty", member(none)],
    ["member-flags", member(second, { flags: 31 })],
    ["member-crc", member(second, { crc: 1 })],
    ["member-cut", member(second).subarray(0, 20)],
    ["zero-then-member", Buffer.concat([Buffer.from([0]), member(second)])],
    ["two-members", Buffer.concat([member(second), member(text)])],
  ]) {
    await unpack(`behind-${name}`, Buffer.concat([whole, tail]), LIMIT);
  }

  for (const [name, max] of [
    ["one", 1],
    ["under", text.length - 1],
    ["exact", text.length],
    ["over", text.length + 1],
  ]) {
    await unpack(`limit-${name}`, whole, max);
  }
  await unpack("limit-one-empty", member(none), 1);
  const pair = Buffer.concat([whole, member(second)]);
  await unpack("limit-pair-under", pair, text.length + second.length - 1);
  await unpack("limit-pair-exact", pair, text.length + second.length);
  await unpack("limit-and-crc", member(text, { crc: 1 }), 5);
  const zeros = Buffer.alloc(200_000);
  await unpack("zeros", member(zeros), LIMIT);
  await unpack("zeros-exact", member(zeros), zeros.length);
  await unpack("zeros-under", member(zeros), zeros.length - 1);
  await unpack("zeros-far-under", member(zeros), 1024);
}

if (process.argv[2] === "small") {
  await small();
  for (const row of rows) console.log(JSON.stringify({ ...row, input: row.input.length / 2 }));
} else if (process.argv[2] === "record") {
  rows.push({ kind: "meta", node: process.versions.node, zlib: process.versions.zlib });
  await all();
  const lines = rows.map((row) => `${JSON.stringify(row)}\n`).join("");
  if (/[^\n\x20-\x7e]/.test(lines)) throw new Error("the record is not ASCII");
  writeFileSync(new URL("./gzip_probe.out", import.meta.url), lines, { flag: "wx" });
  console.log(`rows ${rows.length}`);
} else {
  throw new Error("small or record");
}
