// Compares the generated tables with the copies in crates/zc-libs/src/encoding.rs and reports
// the first difference of each constant. Run: ./x js lanes/f11/verify-encoding-data.mjs
import { readFileSync } from "node:fs";

const root = "/media/1TB-NVMe/zcode-TUI_RustPort/Rust-Port";
const generated = Bun.spawnSync([process.execPath, `${root}/lanes/f11/gen-encoding-data.mjs`, "gb"], { env: process.env }).stdout.toString();
const rust = readFileSync(`${root}/crates/zc-libs/src/encoding.rs`, "utf8");

const extract = (text, name) => {
  const start = text.indexOf(`const ${name}: &str = "`);
  if (start < 0) return null;
  const open = text.indexOf('"', start) + 1;
  const close = text.indexOf('";', open);
  // Rust line continuation: a backslash, the newline and leading whitespace are dropped.
  return text.slice(open, close).replace(/\\\n\s*/g, "");
};

for (const name of ["GBK_BASE", "GBK_OVERLAY", "GB18030_RANGES"]) {
  const want = extract(generated, name);
  const have = extract(rust, name);
  if (have === null) {
    console.log(name, "missing from encoding.rs");
    continue;
  }
  if (want === have) {
    console.log(name, "identical,", want.length, "symbols");
    continue;
  }
  let i = 0;
  while (i < want.length && want[i] === have[i]) i++;
  console.log(name, "DIFFERS at symbol", i, "of", want.length, "/", have.length);
  console.log("  want", JSON.stringify(want.slice(Math.max(0, i - 20), i + 40)));
  console.log("  have", JSON.stringify(have.slice(Math.max(0, i - 20), i + 40)));
}
