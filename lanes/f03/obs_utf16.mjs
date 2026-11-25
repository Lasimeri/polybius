// Observes JS string length and slice; prints Rust test vectors on stdout.
function rustStr(s) {
  let out = '"';
  for (const ch of s) {
    const cp = ch.codePointAt(0);
    if (ch === '"') out += '\\"';
    else if (ch === "\\") out += "\\\\";
    else if (ch === "\n") out += "\\n";
    else if (cp < 0x20 || cp >= 0x7f) out += "\\u{" + cp.toString(16) + "}";
    else out += ch;
  }
  return out + '"';
}
const wf = (s) => s.toWellFormed();
const strs = ["", "abc", "héllo", "中文", "a\u{1F600}b", "\u{1F600}", "\u{1F600}\u{1F600}", "é", "\u{10FFFF}x", "a\u{1F468}‍\u{1F469}b"];
console.log("---- len");
for (const s of strs) console.log(`        (${rustStr(s)}, ${s.length}),`);
console.log("---- slice");
const spans = [[0, 1], [1, 2], [0, 3], [1, 3], [2, 4], [-1, undefined], [-2, undefined], [0, -1], [-3, -1], [3, 1], [5, 5], [100, 200], [0, 100], [-100, 2], [1, undefined], [0, undefined], [2, 3]];
for (const s of ["a\u{1F600}b", "\u{1F600}\u{1F600}", "héllo", "\u{10FFFF}x", ""]) {
  for (const [a, b] of spans) {
    const r = wf(b === undefined ? s.slice(a) : s.slice(a, b));
    console.log(`        (${rustStr(s)}, ${a}, ${b === undefined ? "None" : "Some(" + b + ")"}, ${rustStr(r)}),`);
  }
}
console.log("---- truncate");
for (const s of ["a\u{1F600}b", "\u{1F600}\u{1F600}", "héllo"]) {
  for (const m of [0, 1, 2, 3, 4, 5, 100]) {
    // longest prefix of whole code points with length <= m
    let acc = 0; let out = "";
    for (const ch of s) { if (acc + ch.length > m) break; acc += ch.length; out += ch; }
    console.log(`        (${rustStr(s)}, ${m}, ${rustStr(out)}),`);
  }
}
console.log("---- misc");
console.log("codeUnits", [..."a\u{1F600}"].map((c) => c.length), "\u{1F600}".charCodeAt(0).toString(16), "\u{1F600}".charCodeAt(1).toString(16));
console.log("normalize", "é".normalize("NFC").length);
