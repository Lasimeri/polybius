// What smol-toml 1.6.1 accepts beyond TOML 1.0, and how it reports dates.
import { parse } from "smol-toml";

const show = (doc) => {
  let out;
  try {
    out = JSON.stringify(parse(doc), (k, v) => (typeof v === "bigint" ? "BIG:" + v : v instanceof Date ? "DATE:" + v.toISOString() + (typeof v.isLocal === "function" ? (v.isLocal() ? ":local" : "") : "") : v));
  } catch (e) { out = "ERR " + String(e.message).split("\n")[0]; }
  console.log(JSON.stringify(doc) + " => " + out);
};
for (const d of [
  "[[a]", "a = 1,", "a = {x = 1,}", "a = {x = 1\n}", "a = {\n  x = 1,\n  y = 2,\n}", "a = \"\\e\\x41\"", "t = 07:32", "t = 07:32:00.5", "d = 1979-05-27", "dt = 1979-05-27T07:32:00Z",
  "dt = 1979-05-27 07:32:00", "dt = 1979-05-27T07:32:00-08:00", "dt = 1979-05-27T07:32:00.999999", "a = 1\nb = a", "a = 1 # c", "[a]b = 1", "a = 1 b = 2", "a=1\n\n\n", "a = [1,,2]",
  "a = [,]", "[a.]", "[.a]", "a. b = 1", "a = \"x\" # y", "x = 1_000.5_5", "x = 0xDEAD_beef", "x = 1E3", "x = +inf", "x = -nan", "x = 0e0", "x = 5e+2",
  "\ufeffa = 1", "a = \"\\u00zz\"", "a = \"\\uD800\"", "a = '''\nx'''", "a = \"\"\"\r\nx\"\"\"", "a = \"\"\"a\\\n\n   b\"\"\"", "a = '\t'", "a = 'x'\u007f",
  "a = 0x1_F", "a = 00", "a = -0", "a = +0", "a = 1e+", "a = 1_e5",
]) show(d);
