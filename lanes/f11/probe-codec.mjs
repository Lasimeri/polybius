// Observes how Buffer (as run by bun) encodes and decodes base64, base64url and hex, so that
// zc-libs codec.rs can pin the same results. Run: ./x js lanes/f11/probe-codec.mjs
const show = (label, value) => console.log(label.padEnd(34), JSON.stringify(value));
const hexOf = (buf) => Buffer.from(buf).toString("hex");

// Encoding
for (const s of ["", "f", "fo", "foo", "foob", "fooba", "foobar"]) {
  show(`enc b64 ${JSON.stringify(s)}`, Buffer.from(s).toString("base64"));
  show(`enc b64url ${JSON.stringify(s)}`, Buffer.from(s).toString("base64url"));
}
const allBytes = Buffer.from(Array.from({ length: 256 }, (_, i) => i));
show("enc b64 0..255", allBytes.toString("base64"));
show("enc b64url 0..255", allBytes.toString("base64url"));
show("enc hex 0..16", Buffer.from([0, 1, 15, 16, 255, 171]).toString("hex"));

// Decoding: lenient behaviour of Buffer.from(str, "base64")
const dec = (s, enc = "base64") => hexOf(Buffer.from(s, enc));
const cases = [
  "Zm9vYmFy",
  "Zm9vYg==",
  "Zm9vYg=",
  "Zm9vYg",
  "Zm9vYh",
  "Zm9v\nYmFy",
  " Zm9v Ymf y ",
  "Zm9v=YmFy",
  "Zm9v==YmFy",
  "Zm9vYmFy=extra",
  "Zm9vYmFy===",
  "-_-_",
  "+/+/",
  "-_+/",
  "Z",
  "Zm",
  "Zm9",
  "Zm9vY",
  "!!!!",
  "Zm9v!YmFy",
  "=",
  "====",
  "Zg==Zg==",
  "Z===",
  "Zm9vYmFyZ",
  "éééé",
];
for (const c of cases) {
  show(`dec b64 ${JSON.stringify(c)}`, dec(c));
}
for (const c of ["-_-_", "-_+/", "Zm9vYg", "Zm9vYg==", "Zm9v YmFy", "Zm9vYh"]) {
  show(`dec b64url ${JSON.stringify(c)}`, dec(c, "base64url"));
}
// Decoding hex
for (const c of ["00ff", "00FF", "0", "abc", "abcd1", "zz", "00zz11", "0g", "", "ab cd", "AbCdEf"]) {
  show(`dec hex ${JSON.stringify(c)}`, dec(c, "hex"));
}
