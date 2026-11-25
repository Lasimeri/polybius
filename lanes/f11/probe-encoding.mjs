// Observes iconv-lite decode and encode behaviour on malformed input so that encoding.rs can pin
// the same results. Run: ./x js lanes/f11/probe-encoding.mjs
import { createRequire } from "node:module";
const require = createRequire("/media/1TB-NVMe/zcode-TUI_RustPort/ref/ZCodium-build/node_modules/iconv-lite/");
const iconv = require("./lib/index.js");
const hex = (b) => Buffer.from(b).toString("hex");
const cps = (s) => Array.from(s).map((c) => "U+" + c.codePointAt(0).toString(16).toUpperCase().padStart(4, "0")).join(" ");
const dec = (bytes, enc) => cps(iconv.decode(Buffer.from(bytes, "hex"), enc));

console.log("--- decode gbk/gb2312/gb18030 malformed");
for (const enc of ["gbk", "gb2312", "gb18030"]) {
  for (const h of [
    "41", "80", "ff", "81", "8140", "81ff", "8130", "81308130", "8130813", "81308130ff", "8135f437", "8135f438", "8135f43", "a3", "a3a1", "d6d0cec4", "d6", "d641", "d6d0ce", "81ff41", "8130ff30", "8130 8100".replace(" ", ""),
    "e3329a35", "e3329a36", "90308130", "8431a439", "8431a530", "e3329a3500", "fe39fe39", "fe39fe3a", "ff40",
  ]) {
    console.log(enc.padEnd(8), h.padEnd(12), dec(h, enc));
  }
}
console.log("--- encode");
for (const enc of ["gbk", "gb2312", "gb18030", "cp1252", "latin1", "ascii", "utf16le", "utf16be", "utf16", "cp437", "cp866", "koi8r", "iso-8859-2", "binary"]) {
  const samples = ["", "Az09 ~", "café", "€", "中文", String.fromCodePoint(0x1f600), String.fromCodePoint(0xfffd), "Ā", "¥", String.fromCodePoint(0x2014), "·", "・", "þ"];
  console.log(enc.padEnd(8), samples.map((s) => hex(iconv.encode(s, enc))).join(" | "));
}
console.log("--- lone surrogate encode");
for (const enc of ["gbk", "gb18030", "cp1252", "utf8", "utf16le"]) {
  console.log(enc.padEnd(8), ["\ud83d", "\ude00", "a\ud83db", "\ud83d" + String.fromCodePoint(0x1f600)].map((s) => hex(iconv.encode(s, enc))).join(" | "));
}
console.log("--- decode single-byte");
for (const enc of ["cp1252", "cp437", "cp866", "iso-8859-1", "ascii", "binary", "koi8-r", "macintosh"]) {
  console.log(enc.padEnd(10), dec("00417f80819fa0ffe9", enc));
}
console.log("--- utf16 / utf8 / bom");
console.log("utf16 bom le", dec("fffe41004200", "utf16"), "| bom be", dec("feff00410042", "utf16"), "| none ascii le", dec("4100420043004400450046004700480049004a004b004c004d004e004f00", "utf16"), "| none be", dec("004100420043004400450046004700480049004a004b004c004d004e004f", "utf16"));
console.log("utf16le odd", dec("410042", "utf16le"), "| utf16le bom stripped", dec("fffe4100", "utf16le"), "| utf16be bom stripped", dec("feff0041", "utf16be"), "| utf16le lone surrogate", dec("00d8", "utf16le"), "|", dec("3dd800de", "utf16le"), "|", dec("3dd8", "utf16le"));
console.log("utf8 bom", dec("efbbbf41", "utf8"), "| invalid", dec("41c3", "utf8"), "|", dec("41ff42", "utf8"), "|", dec("e282", "utf8"), "|", dec("f09f98", "utf8"), "|", dec("c080", "utf8"), "|", dec("eda080", "utf8"));
console.log("binary encode", hex(iconv.encode("Ł" + String.fromCodePoint(0x1f600), "binary")), "| encodingExists:", ["utf-8", "UTF8", "gbk", "GB2312", "gb18030", "cp936", "cp932", "cp949", "cp1252", "latin1", "ucs2", "ucs-2", "utf-16le", "UTF-16BE", "windows-1252", "ibm866", "cp65001", "nonsense", "iso-8859-1", "iso_8859_2", "big5", "euc-kr", "shift_jis", "utf-32", "utf-7", "base64", "hex", "binary", "ascii", "us-ascii", "win1251", "koi8-r", "mac", "macintosh", "x-sjis"].map((n) => n + "=" + iconv.encodingExists(n)).join(" "));
console.log("--- streaming gbk");
{
  const d = iconv.getDecoder("gbk");
  const parts = ["d6", "d0ce", "c4", "41", "81"];
  console.log(parts.map((p) => JSON.stringify(d.write(Buffer.from(p, "hex")))).join(" "), JSON.stringify(d.end()));
  const d2 = iconv.getDecoder("gb18030");
  const parts2 = ["81", "30", "81", "30", "81", "3"];
  console.log(parts2.map((p) => JSON.stringify(d2.write(Buffer.from(p.length % 2 ? p + "0" : p, "hex")))).join(" "), JSON.stringify(d2.end()));
}
