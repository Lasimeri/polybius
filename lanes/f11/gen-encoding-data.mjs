// Generates the data tables of zc-libs encoding.rs from the iconv-lite tables.
// Run: ./x js lanes/f11/gen-encoding-data.mjs <part>
// Parts: names (canonical single-byte encodings and the aliases iconv-lite resolves),
//        aliases (Rust source of the alias list), sbcs (Rust source of the single-byte tables),
//        gb (Rust source for GBK and GB18030), check (verifies the compact GB format).
import { createRequire } from "node:module";
const require = createRequire("/media/1TB-NVMe/zcode-TUI_RustPort/ref/ZCodium-build/node_modules/iconv-lite/");
const iconv = require("./lib/index.js");
const generated = require("./encodings/sbcs-data-generated.js");
const manual = require("./encodings/sbcs-data.js");

const part = process.argv[2] ?? "names";
// Only the code pages ZCodium's callers name: cp437 (the fallback of resolveWindowsLocale...),
// cp866 (Russian), cp1252 (tests) and cp850 (the usual Western DOS page); latin1 needs no table.
const wanted = new Set(["cp437", "cp850", "cp866", "windows1252"]);

const all = { ...generated, ...manual };
const canonicalOf = (name) => {
  let key = name;
  for (let i = 0; i < 10 && typeof all[key] === "string"; i++) key = all[key];
  return typeof all[key] === "object" ? key : undefined;
};

if (part === "names") {
  const kinds = Object.entries(all).filter(([, v]) => typeof v === "object").map(([k]) => k);
  console.log("canonical sbcs:", kinds.join(" "));
  console.log("missing from wanted:", [...wanted].filter((w) => !kinds.includes(w)).join(" "));
  console.log("ascii spec:", JSON.stringify(all.ascii).slice(0, 120));
}

if (part === "aliases") {
  const aliases = new Map();
  for (const [alias, target] of Object.entries(all)) {
    if (typeof target !== "string") continue;
    const canonical = canonicalOf(alias);
    if (!canonical || !wanted.has(canonical)) continue;
    if (!aliases.has(canonical)) aliases.set(canonical, []);
    aliases.get(canonical).push(alias);
  }
  let line = "";
  for (const [canonical, list] of aliases) {
    line += `${canonical}=${list.join(",")};`;
  }
  console.log(`const SBCS_ALIASES: &str = "${line}";`);
}

const rustString = (text) => {
  let out = "";
  for (const ch of text) {
    const cp = ch.codePointAt(0);
    if (cp === 0x5c) out += "\\\\";
    else if (cp === 0x22) out += '\\"';
    else if (cp < 0x20 || (cp >= 0x7f && cp < 0xa0) || cp === 0xfffd || cp === 0xa0 || cp === 0xad)
      out += `\\u{${cp.toString(16)}}`;
    else out += ch;
  }
  return out;
};

if (part === "sbcs") {
  let total = 0;
  for (const name of [...wanted].sort()) {
    const spec = all[name];
    const chars = spec.chars;
    const high = chars.length === 256 ? chars.slice(128) : chars;
    total += high.length;
    console.log(`    ("${name}", "${rustString(high)}"),`);
  }
  console.error("tables:", wanted.size, "chars:", total);
}

if (part === "check-sbcs") {
  // FNV-1a over the 128 decoded high-half characters (UTF-16 units, little endian) of every table.
  let h = 0x811c9dc5;
  for (const name of [...wanted].sort()) {
    const text = iconv.decode(Buffer.from(Array.from({ length: 128 }, (_, i) => 128 + i)), name);
    for (let i = 0; i < text.length; i++) {
      const unit = text.charCodeAt(i);
      for (const byte of [unit & 255, unit >> 8]) {
        h ^= byte;
        h = Math.imul(h, 0x01000193) >>> 0;
      }
    }
  }
  console.log("// sbcs FNV-1a:", "0x" + h.toString(16), "tables:", wanted.size);
}

// ---- GBK / GB18030 -------------------------------------------------------------------------
// Compact text format: printable ASCII symbols (no quote, no backslash) carry little-endian
// base-44 variable-length integers (symbols 0..43 end a number, 44..87 continue it); '}' and '~'
// are markers.
const ALPHABET = (() => {
  const symbols = [];
  for (let c = 0x23; c <= 0x7c; c++) if (c !== 0x5c) symbols.push(String.fromCharCode(c));
  return symbols;
})();
const RADIX = 44;
const putVar = (value) => {
  let out = "";
  for (;;) {
    const low = value % RADIX;
    value = Math.floor(value / RADIX);
    if (value > 0) out += ALPHABET[RADIX + low];
    else {
      out += ALPHABET[low];
      return out;
    }
  }
};
const zigzag = (d) => (d >= 0 ? d * 2 : -d * 2 - 1);

function loadChunks(chunks) {
  // The cells exactly as iconv-lite's _addDecodeChunk fills its decoding trie.
  const cells = new Map();
  for (const chunk of chunks) {
    let addr = parseInt(chunk[0], 16);
    for (let k = 1; k < chunk.length; k++) {
      const piece = chunk[k];
      if (typeof piece === "string") {
        for (const ch of piece) cells.set(addr++, ch.codePointAt(0));
      } else {
        let code = cells.get(addr - 1) + 1;
        for (let l = 0; l < piece; l++) cells.set(addr++, code++);
      }
    }
  }
  return cells;
}

if (part === "gb" || part === "check") {
  const cp936 = require("./encodings/tables/cp936.json");
  const added = require("./encodings/tables/gbk-added.json");
  const base = loadChunks(cp936);
  const overlayAll = loadChunks(added);
  const special = [...overlayAll.entries()].filter(([a]) => a > 0xffff);
  const overlay = new Map([...overlayAll.entries()].filter(([a]) => a <= 0xffff));
  const doubles = [...base.entries()].filter(([a]) => a >= 0x100);
  const singles = [...base.entries()].filter(([a]) => a < 0x100);
  const cellIndex = (addr) => ((addr >> 8) - 0x81) * 191 + ((addr & 0xff) - 0x40);
  const total = 126 * 191;
  const outside = [...doubles, ...overlay.entries()].filter(
    ([a, cp]) => (a >> 8) < 0x81 || (a >> 8) > 0xfe || (a & 0xff) < 0x40 || (a & 0xff) > 0xfe || (a & 0xff) === 0x7f || cp > 0xffff,
  );
  const flat = new Array(total).fill(0);
  for (const [addr, cp] of doubles) flat[cellIndex(addr)] = cp;
  // Base text: literal zigzag deltas, '}' + n for n gap cells... see decoder in encoding.rs.
  let text = "";
  let previous = 0;
  let gap = 0;
  let run = 0;
  const flushGap = () => {
    if (gap > 0) {
      text += "}" + putVar(gap - 1);
      gap = 0;
    }
  };
  const flushRun = () => {
    if (run > 0) {
      text += run >= 3 ? "~" + putVar(run - 3) : putVar(zigzag(1)).repeat(run);
      run = 0;
    }
  };
  for (const cp of flat) {
    if (cp === 0) {
      flushRun();
      gap++;
      continue;
    }
    flushGap();
    const delta = cp - previous;
    previous = cp;
    if (delta === 1) {
      run++;
      continue;
    }
    flushRun();
    text += putVar(zigzag(delta));
  }
  flushRun();
  flushGap();
  // Overlay runs: (cells since the end of the previous run, zigzag first-cp delta, length - 1).
  const sorted = [...overlay.entries()].sort((a, b) => a[0] - b[0]);
  const runs = [];
  for (const [addr, cp] of sorted) {
    const last = runs[runs.length - 1];
    if (last && cellIndex(addr) === last.index + last.len && cp === last.cp + last.len) last.len++;
    else runs.push({ index: cellIndex(addr), cp, len: 1 });
  }
  let overlayText = "";
  let endIndex = 0;
  let lastCp = 0;
  for (const r of runs) {
    overlayText += putVar(r.index - endIndex) + putVar(zigzag(r.cp - lastCp)) + putVar(r.len - 1);
    endIndex = r.index + r.len;
    lastCp = r.cp + r.len - 1;
  }
  const ranges = require("./encodings/tables/gb18030-ranges.json");
  let rangeText = "";
  let pu = 0;
  let pg = 0;
  for (let i = 0; i < ranges.uChars.length; i++) {
    rangeText += putVar(ranges.uChars[i] - pu) + putVar(ranges.gbChars[i] - pg);
    pu = ranges.uChars[i];
    pg = ranges.gbChars[i];
  }
  if (part === "gb") {
    console.log("// single-byte cells that are not identity:", JSON.stringify(singles.filter(([a, cp]) => a !== cp)));
    console.log("// cells outside the 2-byte grid or beyond BMP:", JSON.stringify(outside));
    console.log("// four-byte specials:", JSON.stringify(special.map(([a, cp]) => [a.toString(16), cp.toString(16)])));
    console.log("// doubles:", doubles.length, "overlay cells:", overlay.size, "overlay runs:", runs.length, "text chars:", text.length, "overlay chars:", overlayText.length, "ranges:", ranges.uChars.length, rangeText.length);
    const chunked = (name, body) => {
      // Lines of at most 92 symbols joined by Rust's backslash line continuation.
      const lines = [];
      for (let i = 0; i < body.length; i += 92) lines.push(body.slice(i, i + 92));
      console.log(`const ${name}: &str = "\\\n${lines.join("\\\n")}";`);
    };
    chunked("GBK_BASE", text);
    chunked("GBK_OVERLAY", overlayText);
    chunked("GB18030_RANGES", rangeText);
    // FNV-1a over the 24066 base cells (u16 little endian) and over the overlaid table.
    const fnv = (cells) => {
      let h = 0x811c9dc5;
      for (const v of cells) {
        for (const byte of [v & 255, (v >> 8) & 255]) {
          h ^= byte;
          h = Math.imul(h, 0x01000193) >>> 0;
        }
      }
      return h;
    };
    const overlayCells = [...flat];
    for (const [addr, cp] of overlay) overlayCells[cellIndex(addr)] = cp;
    console.log("// FNV-1a base:", "0x" + fnv(flat).toString(16), "overlaid:", "0x" + fnv(overlayCells).toString(16));
  } else {
    const symbolIndex = new Map(ALPHABET.map((s, i) => [s, i]));
    const readVar = (s, pos) => {
      let value = 0;
      let mul = 1;
      for (;;) {
        const d = symbolIndex.get(s[pos++]);
        if (d >= RADIX) {
          value += (d - RADIX) * mul;
          mul *= RADIX;
        } else {
          return [value + d * mul, pos];
        }
      }
    };
    const unzig = (z) => (z % 2 === 0 ? z / 2 : -(z + 1) / 2);
    // Decode the base text.
    const back = [];
    let pos = 0;
    let prev = 0;
    while (pos < text.length) {
      const c = text[pos];
      if (c === "}") {
        const [n, next] = readVar(text, pos + 1);
        for (let i = 0; i < n + 1; i++) back.push(0);
        pos = next;
      } else if (c === "~") {
        const [n, next] = readVar(text, pos + 1);
        for (let i = 0; i < n + 3; i++) back.push((prev += 1));
        pos = next;
      } else {
        const [z, next] = readVar(text, pos);
        prev += unzig(z);
        back.push(prev);
        pos = next;
      }
    }
    // Overlay.
    pos = 0;
    let index = 0;
    let cp = 0;
    const overlayBack = [...back];
    while (pos < overlayText.length) {
      let [skip, p1] = readVar(overlayText, pos);
      let [z, p2] = readVar(overlayText, p1);
      let [len1, p3] = readVar(overlayText, p2);
      pos = p3;
      index += skip;
      cp += unzig(z);
      for (let i = 0; i <= len1; i++) overlayBack[index + i] = cp + i;
      index += len1 + 1;
      cp += len1;
    }
    let mismatches = 0;
    for (let i = 0; i < total; i++) if ((back[i] ?? 0) !== flat[i]) mismatches++;
    // Ranges.
    const rb = [];
    pos = 0;
    pu = 0;
    pg = 0;
    while (pos < rangeText.length) {
      let [du, a] = readVar(rangeText, pos);
      let [dg, b] = readVar(rangeText, a);
      pos = b;
      pu += du;
      pg += dg;
      rb.push([pu, pg]);
    }
    const rangeOk = rb.length === ranges.uChars.length && rb.every(([u, g], i) => u === ranges.uChars[i] && g === ranges.gbChars[i]);
    console.log("base cells", back.length, "of", total, "mismatches", mismatches, "ranges ok", rangeOk);
    // Every 2-byte code through the compact tables vs. the real codec (gb2312 = base, gbk and gb18030 = overlay).
    let diff = 0;
    for (const enc of ["gb2312", "gbk", "gb18030"]) {
      const cells = enc === "gb2312" ? back : overlayBack;
      for (let lead = 0x81; lead <= 0xfe; lead++) {
        for (let trail = 0x40; trail <= 0xfe; trail++) {
          if (trail === 0x7f) continue;
          const mine = cells[cellIndex((lead << 8) | trail)];
          const real = iconv.decode(Buffer.from([lead, trail]), enc);
          const expected = mine ? String.fromCodePoint(mine) : null;
          const ok = expected === null ? real.startsWith("�") : real === expected;
          if (!ok) diff++;
        }
      }
    }
    console.log("decode differences vs iconv-lite over all 2-byte codes:", diff);
    // Encoding spot checks the Rust tests will pin.
    const sample = ["A", "€", "中文", "¤", "·", String.fromCodePoint(0x2014), "\u0080", String.fromCodePoint(0x1f600), "", "　", "é"];
    for (const enc of ["gb2312", "gbk", "gb18030"]) {
      console.log(enc, sample.map((s) => iconv.encode(s, enc).toString("hex")).join(" "));
    }
  }
}
