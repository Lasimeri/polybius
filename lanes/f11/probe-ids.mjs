// Runs ZCodium's own uuidv7 / createUuid (TypeScript, executed directly by bun) at fixed times
// to pin the deterministic part of the layout. Run: ./x js lanes/f11/probe-ids.mjs
import { uuidv7, createUuid } from "/media/1TB-NVMe/zcode-TUI_RustPort/ZCodium/packages/shared/src/uuid.ts";

const times = [0, 1, 1700000000000, 281474976710655, 281474976710656, 281474976710657, -1, 1.9];
for (const t of times) {
  const id = uuidv7(t);
  // Everything but the random bits: first 12 hex digits, version nibble, variant bits.
  console.log(String(t).padEnd(16), id.slice(0, 13), "version", id[14], "variant", id[19], "len", id.length);
}
const ids = new Set();
for (let i = 0; i < 2000; i++) ids.add(createUuid());
const sample = createUuid();
console.log("v4 sample shape", sample.replace(/[0-9a-f]/g, "x"), "version", sample[14], "variant", "89ab".includes(sample[19]));
console.log("v4 unique of 2000:", ids.size);
console.log("v7 same ms, shape:", uuidv7(5).replace(/[0-9a-f]/g, "x"));
