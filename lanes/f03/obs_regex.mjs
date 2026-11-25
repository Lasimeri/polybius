// Observes JS RegExp behaviour; prints Rust test vectors on stdout.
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
const opt = (v) => (v === undefined ? "None" : `Some(${rustStr(v)})`);
const results = [];
function exec(pat, flags, text, lastIndex = 0) {
  let re;
  try { re = new RegExp(pat, flags); } catch (e) { console.log(`// ${rustStr(pat)} ${flags}: SyntaxError ${e.message}`); return; }
  re.lastIndex = lastIndex;
  const m = re.exec(text);
  let names = "";
  if (m && m.groups) names = `, &[${Object.entries(m.groups).map(([k, v]) => `(${rustStr(k)}, ${opt(v)})`).join(", ")}]`;
  else names = ", &[]";
  const body = m ? `Some((${m.index}, ${rustStr(m[0])}, &[${[...m].slice(1).map(opt).join(", ")}]${names}))` : "None";
  console.log(`        (${rustStr(pat)}, ${rustStr(flags)}, ${rustStr(text)}, ${lastIndex}, ${body}),`);
}
console.log("---- exec");
const cases = [
  ["abc", "", "xxabcxx"], ["a|ab", "", "abc"], ["(a)|(b)", "", "b"], ["(?:a|b)+", "", "abab"], ["a*?", "", "aaa"], ["a+?", "", "aaa"],
  ["(a+)(b+)?", "", "aac"], ["a{2,3}", "", "aaaa"], ["a{,3}", "", "a{,3}"], ["a{", "", "a{"], ["x{1", "", "x{1"], ["{", "", "{"], ["}", "", "}"], ["]", "", "]"],
  ["a{2}", "", "caab"], ["a{2,}", "", "aaaa"], ["a{0}", "", "a"], ["a{1,2}?", "", "aa"], ["\\d+", "", "abc 123 def"], ["\\d+", "u", "\u0663\u0664 7"],
  ["\\w+", "", "h\u00e9llo"], ["\\w+", "u", "h\u00e9llo"], ["\\W", "", "\u00e9"], ["\\w", "iu", "\u017f"], ["\\w", "i", "\u017f"], ["\\w", "iu", "\u212a"],
  ["\\bfoo\\b", "", "a foo b"], ["\\b\u00e9", "", "\u00e9"], ["\\B\u00e9", "", "\u00e9"], ["\\bfoo", "u", "foo"], ["\\b", "", ""], ["\\B", "", ""], ["\\b", "", "!"],
  ["a\\b", "", "a\u00e9"], ["\\s+", "", "a\u00a0\ufeff\u2028b"], ["\\s", "", "\u0085"], ["\\S", "", "\u0085"], ["\\s", "", "\u180e"], ["\\s", "", "\u200b"],
  ["\\s+", "", " \t\n\u000b\f\r\u1680\u2000\u200a\u202f\u205f\u3000x"], ["\\S+", "", "  ab\u00a0cd"],
  [".", "", "\n"], [".", "", "\r"], [".", "", "\u2028"], [".", "", "\u2029"], [".", "", "\u0085"], [".", "s", "\n"], [".+", "", "ab\ncd"], [".+", "s", "ab\ncd"], [".+", "", "ab\rcd"],
  ["^b", "", "a\nb"], ["^b", "m", "a\nb"], ["a$", "m", "a\nb"], ["a$", "", "a\nb"], ["a$", "", "a\n"], ["^b", "m", "a\rb"], ["a$", "m", "a\rb"], ["a$", "m", "a\r\nb"],
  ["^b", "m", "a\r\nb"], ["^b", "m", "a\u2028b"], ["^", "", ""], ["$", "", ""], ["^$", "m", "\n"], ["^\\s*$", "m", "a\n  \nb"],
  ["\\u00e9", "", "\u00e9"], ["\\u{1F600}", "u", "\u{1F600}"], ["\\u{1F600}", "", "u{1F600}"], ["\\ud83d\\ude00", "", "\u{1F600}"], ["\\ud83d\\ude00", "u", "\u{1F600}"],
  ["\\u{41}", "u", "A"], ["\\u{41}", "", "uuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuu"], ["\\x41", "", "A"], ["\\x4", "", "x4"], ["\\xg1", "", "xg1"], ["\\u12", "", "u12"],
  ["\\cJ", "", "\n"], ["\\c", "", "\\c"], ["\\c1", "", "\\c1"], ["[\\c1]", "", "\u0011"], ["[\\c_]", "", "\u001f"], ["\\0", "", "\u0000"], ["\\012", "", "\n"], ["[\\0]", "", "\u0000"], ["[\\012]", "", "\n"],
  ["\\1", "", "\u0001"], ["\\08", "", "\u00008"], ["\\8", "", "8"], ["\\9", "", "9"], ["\\400", "", " 0"], ["\\377", "", "\u00ff"], ["\\-", "", "-"], ["\\a", "", "a"], ["\\_", "", "_"], ["\\/", "", "/"],
  ["a/b", "", "a/b"], ["\\k", "", "k"], ["\\p{L}", "", "p{L}"], ["\\P", "", "P"], ["[\\b]", "", "\b"], ["\\t\\n\\v\\f\\r", "", "\t\n\u000b\f\r"],
  ["[a-z]+", "i", "ABC"], ["[^a-z]", "", "ab1"], ["[^]", "", "\n"], ["[]", "", "a"], ["[^]+", "", "a\nb"], ["[\\d-x]+", "", "1-x"], ["[a-\\d]+", "", "a-5"], ["[\\w-]+", "", "ab-c d"],
  ["[a\\-z]+", "", "a-z"], ["[+--]+", "", ",+-"], ["[\\]]", "", "]"], ["[[]", "", "["], ["[a-]+", "", "a-"], ["[-a]+", "", "-a"], ["[\\^a]+", "", "^a"], ["[^\\]]+", "", "ab]"],
  ["[a&&b]+", "", "a&b"], ["[a~~b]+", "", "a~b"], ["[a||b]+", "", "a|b"], ["[a--]+", "", "a-"], ["[\\s\\S]+", "", "a\nb"], ["[\\S\\s]", "", "\n"], ["[^\\s\\d]+", "", "12ab34"],
  ["[\\W]+", "", "ab!?cd"], ["[^\\W]+", "", "!!ab"], ["[\\D]+", "", "12ab34"], ["[a-c\\u00e9]+", "", "\u00e9ab"], ["[\u00e9-\u00ff]+", "", "a\u00e9\u00ffb"], ["[\\u{1F600}-\\u{1F64F}]", "u", "x\u{1F602}"],
  ["[\ud83d\ude00]", "u", "\u{1F600}"], ["\\p{L}+", "u", "h\u00e9llo w\u00f6rld"], ["\\p{Lu}", "u", "abC"], ["\\P{L}+", "u", "ab12cd"], ["\\p{Script=Greek}+", "u", "ab\u03b1\u03b2\u03b3c"],
  ["\\p{Emoji}", "u", "a\u{1F600}"], ["[\\p{L}\\d]+", "u", "!ab12!"], ["\\p{Letter}", "u", "1a"], ["\\p{sc=Latin}+", "u", "\u03b1ab"], ["\\p{ASCII}+", "u", "\u00e9ab"], ["\\p{Any}", "u", "\n"],
  ["\\p{Nd}+", "u", "ab\u0663\u0664"], ["[^\\p{L}]", "u", "a1"], ["\\P{Lu}", "u", "Ab"], ["\\p{Lu}", "iu", "a"], ["\\p{Ll}", "iu", "A"],
  ["stra\u00dfe", "i", "STRASSE"], ["\u00e9", "i", "\u00c9"], ["\u03c3", "i", "\u03c2"], ["i", "i", "\u0130"], ["\u0131", "i", "I"], ["k", "iu", "\u212a"], ["\u212a", "iu", "k"], ["[a-z]", "iu", "\u017f"],
  ["\u00df", "iu", "\u1e9e"], ["\u00df", "i", "\u1e9e"], ["[\u00e0-\u00ff]+", "i", "\u00c0\u00c9"], ["\\u00c9", "i", "\u00e9"], ["Z", "i", "z"],
  ["(?<year>\\d{4})-(?<m>\\d\\d)", "", "on 2024-05-06"], ["(?<a>x)|(?<b>y)", "", "y"], ["(?<$a_1>x)", "", "x"], ["(?<\u00e9t\u00e9>x)", "", "x"], ["(?:)", "", "abc"], ["a|", "", "b"], ["|a", "", "a"], ["()", "", "x"],
  ["(a)|b", "", "b"], ["((a)|(b))+", "", "ab"], ["(a*)*", "", "b"], ["(a*)+", "", "b"], ["(a|ab)(c|bcd)(d*)", "", "abcd"], ["(.*)(\\d+)", "", "abc123"], ["(.*?)(\\d+)", "", "abc123"],
  ["(?:(a)|b)*", "", "ab"], ["(z)((a+)?(b+)?(c))*", "", "zaacbbbcac"], ["(?:a+)+b", "", "aaab"], ["^(?:a|ab)+$", "", "aab"], ["x*", "", "abc"], ["a{2,3}?", "", "aaaa"],
  ["(a)(b)(c)(d)(e)(f)(g)(h)(i)(j)(k)", "", "abcdefghijk"], ["((((((((((a))))))))))", "", "a"], ["\\d{3}-\\d{4}", "", "call 555-1234 now"],
  ["[\\u4e00-\\u9fa5]+", "", "ab\u4e2d\u6587cd"], ["\\.", "", "a.b"], ["\\$\\{(\\w+)\\}", "", "x ${name} y"], ["[.*+?^${}()|[\\]\\\\]", "", "a.b"], ["\\bcat\\b", "i", "The CAT sat"],
  ["^\\s+|\\s+$", "g", "  hi  "], ["\\r?\\n", "", "a\r\nb"], ["(\\d+)\\.(\\d+)", "", "v1.22"], ["\\/\\*[\\s\\S]*?\\*\\/", "", "a /* c */ b"], ["^#{1,6}\\s", "", "## title"],
];
for (const [p, f, t] of cases) exec(p, f, t);
console.log("---- sticky and lastIndex");
for (const [p, f, t, li] of [
  ["a", "y", "ba", 0], ["a", "y", "ba", 1], ["a", "gy", "aab", 1], ["a", "gy", "aab", 2], ["a", "g", "aab", 2], ["\\bb", "y", "ab", 1], ["^b", "y", "ab", 1], ["^b", "my", "a\nb", 2], ["b", "y", "ab", 5],
  ["a*", "y", "baa", 0], ["a*", "y", "baa", 1], ["a*", "g", "baa", 3], ["a*", "g", "baa", 4], ["\\b", "g", "ab cd", 1], ["\\b", "g", "ab cd", 2], ["\\w+", "gy", "ab cd", 2], ["\\w+", "gy", "ab cd", 3],
  ["x", "g", "\u{1F600}x", 1], ["x", "gu", "\u{1F600}x", 2],
]) exec(p, f, t, li);
console.log("---- matchAll");
function all(pat, flags, text) {
  const re = new RegExp(pat, flags.includes("g") ? flags : flags + "g");
  const ms = [...text.matchAll(re)];
  console.log(`        (${rustStr(pat)}, ${rustStr(flags)}, ${rustStr(text)}, &[${ms.map((m) => `(${m.index}, ${rustStr(m[0])})`).join(", ")}]),`);
}
for (const [p, f, t] of [
  ["a*", "", "baaab"], ["a*", "", ""], ["\\b", "", "ab cd"], ["(?:)", "u", "\u{1F600}"], ["(?:)", "u", "a\u{1F600}b"], ["^", "m", "a\nb\n"], ["$", "m", "a\nb"], ["", "", "ab"],
  ["\\d+", "", "1 22 333"], ["(a)|b", "", "abab"], ["a|ab", "", "abab"], ["[a-c]", "i", "AbCd"], ["\\s*", "", "a b"], ["x*", "u", "\u{1F600}x\u{1F600}"], ["\\B", "", "abc"], ["a??", "", "aa"],
  [".", "u", "a\u{1F600}b"], ["\\w+|\\W+", "", "ab, cd"], ["a*?", "", "aa"], ["(?:a|)", "", "ba"],
]) all(p, f, t);
console.log("---- replace");
function rep(pat, flags, text, r) {
  const re = new RegExp(pat, flags);
  console.log(`        (${rustStr(pat)}, ${rustStr(flags)}, ${rustStr(text)}, ${rustStr(r)}, ${rustStr(text.replace(re, r))}),`);
}
for (const [p, f, t, r] of [
  ["b", "", "abcb", "X"], ["b", "g", "abcb", "X"], ["(a)(b)", "", "xaby", "$2$1"], ["(a)(b)", "", "xaby", "[$&]"], ["(a)(b)", "", "xaby", "[$`|$']"], ["(a)(b)", "", "xaby", "$$"], ["(a)(b)", "", "xaby", "$$1"],
  ["(a)(b)", "", "xaby", "$0"], ["(a)(b)", "", "xaby", "$3"], ["(a)(b)", "", "xaby", "$10"], ["(a)(b)", "", "xaby", "$01"], ["(a)(b)", "", "xaby", "$001"], ["(a)", "", "xay", "$10"], ["(a)", "", "xay", "$11"],
  ["(a)(b)(c)(d)(e)(f)(g)(h)(i)(j)", "", "abcdefghij", "$10-$1"], ["(a)(b)(c)(d)(e)(f)(g)(h)(i)(j)", "", "abcdefghij", "$11"], ["(a)(b)(c)(d)(e)(f)(g)(h)(i)(j)", "", "abcdefghij", "$010"],
  ["(?<x>a)(?<y>b)", "", "xaby", "$<y>$<x>"], ["(?<x>a)", "", "xay", "$<z>"], ["(?<x>a)", "", "xay", "$<x"], ["(?<x>a)", "", "xay", "$<>"], ["(a)", "", "xay", "$<x>"], ["(a)", "", "xay", "$<"],
  ["(a)|(b)", "", "b", "[$1|$2]"], ["(a)|(b)", "g", "ab", "[$1|$2]"], ["a", "", "a", "$"], ["a", "", "a", "x$"], ["a", "", "a", "$x"], ["a", "", "a", "$&$&"], ["a", "", "bab", "$`"], ["a", "", "bab", "$'"],
  ["x*", "g", "abc", "-"], ["x*", "", "abc", "-"], ["", "g", "abc", "-"], ["(?:)", "gu", "\u{1F600}a", "-"], ["a*", "g", "baaac", "<$&>"], ["\\s+", "g", "a  b \t c", " "], ["^", "gm", "a\nb", "> "], ["$", "gm", "a\nb", ";"],
  ["(\\w+)@(\\w+)", "", "joe@host", "$2:$1"], ["\\.", "g", "a.b.c", "\\"], ["\\\\", "g", "a\\b", "/"], ["o", "g", "foo", "$&$&"], ["(o)", "g", "foo", "$1$1"], ["", "", "", "x"], ["x", "", "", "y"],
  ["a", "y", "ba", "X"], ["a", "gy", "aab", "X"], ["a", "gy", "baa", "X"], ["(\\d+)", "g", "a1b22", "<$1>"], ["B", "gi", "abBb", "x"],
]) rep(p, f, t, r);
console.log("---- split");
function split(pat, flags, text, limit) {
  const re = new RegExp(pat, flags);
  const out = limit === undefined ? text.split(re) : text.split(re, limit);
  console.log(`        (${rustStr(pat)}, ${rustStr(flags)}, ${rustStr(text)}, ${limit === undefined ? "None" : "Some(" + limit + ")"}, &[${out.map(opt).join(", ")}]),`);
}
for (const [p, f, t, l] of [
  [",", "", "a,b,c"], [",", "", ""], [",", "", ","], [",", "", "a,"], [",", "", ",a"], ["x*", "", ""], ["x*", "", "abc"], ["", "", "abc"], ["", "", ""], ["(?:)", "u", "a\u{1F600}b"],
  ["\\s*,\\s*", "", "a , b,c ,d"], ["(,)", "", "a,b"], ["(-)|(\\+)", "", "1-2+3"], ["(a)|b", "", "xaybz"], ["\\d", "", "a1b2c"], [",", "", "a,b,c", 2], [",", "", "a,b,c", 0], [",", "", "a,b,c", 10],
  ["(,)", "", "a,b,c", 3], ["\\s+", "", "  a  b  "], ["a*", "", "baab"], ["a*?", "", "ab"], ["b", "i", "aBc"], ["\\r?\\n", "", "a\r\nb\nc"], ["$", "", "ab"], ["^", "m", "a\nb"], ["\\b", "", "ab cd"],
  ["(?=x)", "", "x"].slice(0, 0).length ? ["", "", ""] : ["z", "", "abc"], ["[,;]", "", "a,b;c"], [",", "y", "a,b"], ["a|b", "", "xaybz"], ["(a)?b", "", "xbyabz"],
]) if (p !== undefined) split(p, f, t, l);
console.log("---- source and flags");
for (const [p, f] of [["", ""], ["a/b", ""], ["a\\/b", ""], ["[/]", ""], ["\n", ""], ["\\n", ""], ["a\rb", ""], ["\u2028", ""], ["abc", "yg"], ["abc", "mi"], ["abc", "suimgy"], ["abc", "dgimsuy"], ["[\\/]", ""], ["\\\\/", ""], ["/", "g"], ["[/\\]/]", ""]]) {
  const re = new RegExp(p, f);
  console.log(`        (${rustStr(p)}, ${rustStr(f)}, ${rustStr(re.source)}, ${rustStr(re.flags)}),`);
}
console.log("---- errors");
for (const [p, f] of [
  ["(", ""], [")", ""], ["[", ""], ["a**", ""], ["*a", ""], ["+", ""], ["?", ""], ["a{2,1}", ""], ["\\", ""], ["(?<n>a)(?<n>b)", ""], ["(?<1a>x)", ""], ["[b-a]", ""], ["\\u{110000}", "u"], ["\\p{Foo}", "u"], ["(?", ""], ["(?:", ""],
  ["a", "gg"], ["a", "x"], ["a", "uv"], ["\\-", "u"], ["\\a", "u"], ["a{", "u"], ["}", "u"], ["]", "u"], ["{1}", ""], ["x{1}{2}", ""], ["(?=a)", ""], ["(?!a)", ""], ["(?<=a)", ""], ["(?<!a)", ""], ["(a)\\1", ""],
  ["\\k<n>(?<n>a)", ""], ["(?<n>a)\\k<n>", ""], ["\\k<n>", ""], ["(?<n>a)\\k", ""], ["(?i)a", ""], ["(?P<n>a)", ""], ["a|*", ""], ["^*", ""], ["$+", ""], ["\\b+", ""], ["(?:a)*+", ""], ["a++", ""], ["[\\d-\\w]", "u"], ["[\\w-a]", ""],
  ["\\c", "u"], ["\\00", "u"], ["\\1", "u"], ["(?<a>.)\\2", ""], ["\\p{L}", ""], ["\\u{1F600}", ""], ["[", "u"], ["a", "v"], ["[a-z&&[aeiou]]", "v"],
]) {
  try { const re = new RegExp(p, f); console.log(`        (${rustStr(p)}, ${rustStr(f)}, "ok"),`); } catch (e) { console.log(`        (${rustStr(p)}, ${rustStr(f)}, ${rustStr(e.name + ": " + e.message)}),`); }
}
