// Observes JSON.parse + JSON.stringify; prints Rust test vectors on stdout.
function rustStr(s) {
  let out = '"';
  for (const ch of s) {
    const cp = ch.codePointAt(0);
    if (ch === '"') out += '\\"';
    else if (ch === "\\") out += "\\\\";
    else if (ch === "\n") out += "\\n";
    else if (ch === "\r") out += "\\r";
    else if (ch === "\t") out += "\\t";
    else if (cp < 0x20 || cp >= 0x7f) out += "\\u{" + cp.toString(16) + "}";
    else out += ch;
  }
  return out + '"';
}
const inputs = [
  'null', 'true', 'false', '0', '-0', '1', '-1', '1.5', '1e21', '1e-7', '1E5', '0.1', '123456789012345678', '9007199254740993',
  '18446744073709551615', '-9223372036854775808', '1.0', '100.0', '2.50', '1e400', '5e-324', '0.30000000000000004', '1e20',
  '""', '"a"', '"he said \\"hi\\""', '"back\\\\slash"', '"line\\nbreak\\ttab\\rcr\\bback\\fform"', '"\\u0000\\u0001\\u001f\\u007f"',
  '"\\u2028\\u2029"', '"\\u00e9\\u4e2d\\ud83d\\ude00"', '"</script>"', '"\\/"', '"\\u0027&<>"', '"\\ufffd"', '"\\ud800"x'.slice(0, 0) + '"\\ufeff"',
  '[]', '{}', '[1,2,3]', '[[],{}]', '{"a":1}', '{"b":1,"a":2}', '{"b":1,"2":2,"a":3,"1":4}', '{"10":1,"9":2,"a":3,"01":4,"-1":5,"4294967294":6,"4294967295":7}',
  '{"1":1,"0":0}', '{"":0}', '{"a":{"b":{"c":[1,{"d":null}]}}}', '{"k\\u00e9y":"v","\\ud83d\\ude00":1}', '{"a\\nb":1,"c\\"d":2}',
  '[null,true,false,0,"",[],{}]', '{"a":[],"b":{},"c":[{}],"d":[[]]}', '{"x":[1,[2,[3,[4]]]]}', '{"__proto__":1}',
  '{"a":1,"a":2}', '[1.0,2.50,-0,1e0]', '{"n":-0,"m":0.0}', '[1e21,1e-7,123456789.123456789,0.000001,1e300,-1e-300]',
  '{"deep":{"deeper":{"deepest":{"v":[true,false,null]}}}}',
];
for (const text of inputs) {
  let v;
  try { v = JSON.parse(text); } catch (e) { console.log("// parse error", text, e.message); continue; }
  const compact = JSON.stringify(v);
  const p2 = JSON.stringify(v, null, 2);
  const p0 = JSON.stringify(v, null, 0);
  const p1 = JSON.stringify(v, null, 1);
  const p4 = JSON.stringify(v, null, 4);
  const p10 = JSON.stringify(v, null, 10);
  const p11 = JSON.stringify(v, null, 11);
  const pt = JSON.stringify(v, null, "\t");
  const pab = JSON.stringify(v, null, "abcdefghijklmnop");
  console.log(`        (${rustStr(text)}, ${rustStr(compact)}, ${rustStr(p2)}),`);
  if (p0 !== compact) console.log("// MISMATCH p0");
  if (text === '{"a":{"b":{"c":[1,{"d":null}]}}}' || text === '{"b":1,"2":2,"a":3,"1":4}') {
    console.log("// extras for", text);
    console.log(`        // indent1 ${rustStr(p1)}`);
    console.log(`        // indent4 ${rustStr(p4)}`);
    console.log(`        // indent10 ${rustStr(p10)}`);
    console.log(`        // indent11 ${rustStr(p11)}`);
    console.log(`        // tab ${rustStr(pt)}`);
    console.log(`        // abc ${rustStr(pab)}`);
  }
}
console.log("---- string gap forms");
const v = JSON.parse('{"a":[1,{"b":2}],"c":{}}');
for (const gap of ["\t", "--", "abcdefghijklmnop", "", " ", "\u{1F600}\u{1F600}\u{1F600}\u{1F600}\u{1F600}\u{1F600}", "ab\u{1F600}cdefgh", 3.9, -2, 0, 20, "12345678901"]) {
  console.log(`        (${typeof gap === "string" ? rustStr(gap) : gap + ""}, ${rustStr(JSON.stringify(v, null, gap))}),`);
}
