// Observes JS number printing and parsing; prints Rust test vectors on stdout.
const exprs = [
  "0", "-0.0", "1", "-1", "0.5", "0.1", "0.2", "0.1+0.2", "0.3", "1/3", "2/3", "100", "123456789",
  "1e20", "1e21", "1.5e21", "123456789012345680000", "1e-6", "1e-7", "1.5e-7", "0.000001", "0.0000015",
  "123e-20", "1.7976931348623157e308", "5e-324", "2.2250738585072014e-308", "9007199254740991",
  "9007199254740992", "9007199254740993", "1e15", "1e16", "12345678901234567890", "4.35", "0.1*3",
  "1.005", "255/256", "3.14159265358979", "-1e21", "-1e-7", "1.2345678901234567e-10", "4.9e-324",
  "1e300", "123456.789e3", "0.00001234", "100000000000000000000", "999999999999999900000",
  "1e22", "1.7976931348623157e+308", "6.02214076e23", "299792458", "-123.456", "1e100",
];
for (const e of exprs) {
  const v = Function(`return (${e});`)();
  console.log(`        (${JSON.stringify(e)}, ${e.includes(".") || e.includes("e") || e.includes("/") ? e : e + ".0"}, ${JSON.stringify(String(v))}),`);
}
console.log("---- parse");
const strs = [
  "", " ", "  42  ", "\t\n42\r\n", " 42 ", "﻿42", "​42", "42px", "0x1F", "0X1f", "0b101", "0B11", "0o17", "0O17",
  "-0x1F", "+0x1F", "0x", "0xg", "1e3", "1E3", "1e+3", "1e-3", "1e", "e3", ".5", "5.", ".", "-.5", "+.5", "+5", "-5", "--5",
  "Infinity", "+Infinity", "-Infinity", "infinity", "INFINITY", "NaN", "nan", "1_000", "1,000", "0.0000001", "00012", "-0",
  "1e400", "-1e400", "1e-400", "0x" + "f".repeat(20), "0b" + "1".repeat(60), "12345678901234567890123", "1.7976931348623159e308",
  "9007199254740993", "0.1e1", "1 2", "١٢٣", "0.5e", "5e+", "0b2", "0o8", "  7  ", "\u00857", "7\u0085",
];
for (const s of strs) {
  const v = Number(s);
  console.log(`        (${JSON.stringify(s)}, ${Object.is(v, -0) ? "\"-0\"" : JSON.stringify(String(v))}),`);
}
console.log("---- parseInt");
const pis = [
  ["42", undefined], ["  42  ", undefined], ["42px", undefined], ["-42", undefined], ["+42", undefined], ["0x1F", undefined], ["0x1F", 16],
  ["0x1F", 10], ["1F", 16], ["-0x1F", undefined], ["0", undefined], ["-0", undefined], ["", undefined], ["abc", undefined], ["12", 2], ["101", 2],
  ["z", 36], ["Z", 36], ["zz", 36], ["10", 37], ["10", 1], ["10", 0], ["10", 2.9], ["10", -1], ["9007199254740993", 10],
  ["123456789012345678901234567890", 10], ["ffffffffffffffffffff", 16], ["zzzzzzzzzzzzzzzzzzzz", 36], ["1.9", undefined], ["3e2", undefined],
  ["0b11", undefined], ["0o17", undefined], ["012", undefined], ["08", undefined], ["٣", undefined], [" 7", undefined], ["1".repeat(400), 10],
  ["10000000000000000000000000000000000000000000000000000000000000001", 2], ["1111111111111111111111111111111111111111111111111111111", 2],
  ["77777777777777777777", 8], ["0x", 16], ["-", undefined], ["  -  5", undefined],
];
for (const [s, r] of pis) {
  const v = parseInt(s, r);
  console.log(`        (${JSON.stringify(s)}, ${r === undefined ? 0 : r}, ${Object.is(v, -0) ? "\"-0\"" : JSON.stringify(String(v))}),`);
}
console.log("---- parseFloat");
const pfs = [
  "3.14", "  3.14abc", "-3.14", "+3.14", ".5", "5.", "-.5", "1e3", "1e3x", "1e", "1e+", "1e+5", "1.e5", ".e5", "e5", "Infinity", "-Infinity",
  "+Infinity", "Infinityx", "infinity", "0x1F", "0b1", "", "abc", "1_0", "1.5.5", " 5", "5 ", "-0", "0.0000001", "1e400",
  "1e-400", "123456789012345678901234567890", "--1", "+-1", "1e5e5", "1.2e", ".", "-", "00.5", "0.5e-2xyz", "NaN", "﻿9", " 9",
];
for (const s of pfs) {
  const v = parseFloat(s);
  console.log(`        (${JSON.stringify(s)}, ${Object.is(v, -0) ? "\"-0\"" : JSON.stringify(String(v))}),`);
}
console.log("---- toFixed");
const tfs = [
  [0.5, 0], [1.5, 0], [2.5, 0], [-0.5, 0], [-2.5, 0], [1.005, 2], [1.45, 1], [0.125, 2], [0.375, 2], [10.235, 2], [123.456, 1], [0, 2], [-0, 2],
  [1e21, 2], [1.23e-10, 2], [0.000001, 7], [123456789.123456789, 5], [0.1, 20], [5e-324, 3], [-1.5, 0], [-0.0001, 2], [2.345, 2], [2.5, 1],
  [999.995, 2], [1e20, 2], [0.1 + 0.2, 10], [1 / 3, 15], [255, 0], [0.9999, 3],
];
for (const [x, d] of tfs) {
  console.log(`        (${Object.is(x, -0) ? "-0.0" : String(x).includes(".") || String(x).includes("e") ? String(x) : String(x) + ".0"}, ${d}, ${JSON.stringify(x.toFixed(d))}),`);
}
