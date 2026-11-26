// Lane r1 observation script: JavaScript RegExp behaviour for lookahead, lookbehind and
// backreferences (the patterns zc-regex runs on its backtracking matcher). Prints the Rust test
// tables of crates/zc-regex/tests/lookaround.rs on stdout and the row counts on stderr.
//
// usage: ./x js lanes/r1/lookaround_probe.mjs        (bun, JavaScriptCore: match results)
//        node lanes/r1/lookaround_probe.mjs errors   (V8: SyntaxError messages, the dialect of
//                                                     zc-regex's errors)
//
// Every exec row: pattern, flags, input, the result of exec from lastIndex 0 (UTF-16 index and
// every group, group 0 first, None for undefined), every match of matchAll (with the g flag
// added) and input.replace(regex, "[$&]") with the row's own flags.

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
const groups = (m) => `&[${[...m].map(opt).join(", ")}]`;

// [pattern, flags, inputs]
const execCases = [
  // lookahead
  ["a(?=b)", "", ["ab", "ac", "aab", ""]],
  ["a(?!b)", "", ["ab", "ac", "a", "abac"]],
  ["\\d+(?=px)", "", ["10px 20em", "5em", "1px2px"]],
  ["(?=(\\w+))\\w", "", ["abc", "!"]],
  ["(?!(a))b", "", ["b", "ab"]],
  ["(?=a)*b", "", ["b", "ab"]],
  ["(?=a){2}a", "", ["a", "b"]],
  ["^(?=.*\\d)(?=.*[a-z]).{6,}$", "", ["abc123", "abcdef", "123456", "a1b2c3d4", "a1"]],
  [".*glm-4\\.6(?!v).*", "", ["glm-4.6", "glm-4.6v", "glm-4.6-flash", "GLM-4.6", "x glm-4.6v and glm-4.6", "glm-4.6\nv"]],
  [".*glm-4\\.6(?!v).*", "i", ["GLM-4.6", "GLM-4.6V", "Glm-4.6-Air"]],
  ["foo(?!bar)", "g", ["foobar foobaz foo", "foo"]],
  ["\\b(?=\\w*e)\\w+", "g", ["one two three", "xyz"]],
  ["x(?=y|z)", "", ["xz", "xa", "xy"]],
  ["(?=(a+))a*b\\1", "", ["baaabac", "b"]],
  ["(?=(a+))", "", ["baaabac"]],
  ["(.*?)a(?!(a+)b\\2c)\\2(.*)", "", ["baaabaac"]],
  ["(?=(\\d))\\d(?!\\1)", "g", ["1123344"]],
  ["(?:(?=(\\w))\\w)+", "", ["abc"]],
  ["(?=(a))?a", "", ["a"]],
  ["(?!a|b)\\w", "g", ["abcab"]],
  ["(?=.)", "s", ["a\n"]],
  ["a(?=.)", "", ["a\n", "ab"]],
  ["a(?=.)", "s", ["a\n"]],
  ["^(?=\\w)", "gm", ["a\nb\n\nc", "\n"]],
  ["(?=$)", "gm", ["a\nb"]],
  ["(?=[A-Z])", "g", ["helloWorldFoo"]],
  // lookbehind
  ["(?<=\\$)\\d+(\\.\\d*)?", "", ["cost $10.53", "10", "$.5 $7"]],
  ["(?<!\\$)\\d+", "", ["$10 20", "$1"]],
  ["(?<!\\$)\\b\\d+", "g", ["$10 20 $30 40"]],
  ["(?<=(\\d+)(\\d+))$", "", ["1053"]],
  ["(?<=\\1(a))b", "", ["aab", "ab"]],
  ["(?<=(?<x>a)b)c", "", ["abc", "bc"]],
  ["(?<=^|,)\\w+", "g", ["a,bb,ccc"]],
  ["(?<![a-z])\\d", "g", ["a1 2 b3 4"]],
  ["(?<=a(?=b)b)c", "", ["abc"]],
  ["(?<=\\b)foo", "g", ["foo xfoo foo"]],
  ["(?<=ab*)c", "", ["abbbc", "ac", "c"]],
  ["(?<=a+?)b", "", ["aab"]],
  ["(?<=(a|ab))c", "", ["abc", "ac"]],
  ["(?<=([ab]+))c", "", ["abbac"]],
  ["(?<=([ab]+?))c", "", ["abbac"]],
  ["(?<=(?:a|b)*)c", "", ["abc"]],
  ["(?<=(\\w){3})x", "", ["abcx", "abx"]],
  ["(?<=\\d{2})x", "g", ["1x12x123x"]],
  ["(?<=é)x", "", ["éx", "ex"]],
  ["(?<=\u{1F600})x", "u", ["\u{1F600}x"]],
  ["(?<=a)\u{1F600}", "", ["a\u{1F600}"]],
  ["é(?=x)", "", ["aéx"]],
  ["(?<!^)x", "", ["xx"]],
  ["(?<!^)x", "m", ["x\nxx"]],
  ["(?<=^\\s*)#", "gm", ["  # a\n# b\nc #"]],
  ["(?<=\\bfoo)bar", "", ["foobar", "xfoobar"]],
  ["(?<=a)b", "i", ["AB", "ab"]],
  ["(?<=ab)c", "i", ["ABC"]],
  ["(?<=\\p{Lu})\\p{Ll}", "u", ["aBc", "abc"]],
  ["(?<=\\d)(?=(\\d{3})+$)", "g", ["1234567", "123"]],
  ["(?<=a)(?=b)", "g", ["aabb"]],
  ["(?<!(a))b", "", ["ab", "b"]],
  ["(?<=(a)(?!b))\\w", "g", ["ab ac"]],
  ["(?<=\\n)\\w", "g", ["a\nb\r\nc"]],
  // backreferences
  ["(a)\\1", "", ["aa", "ab"]],
  ["(\\w)\\1", "g", ["hello bookkeeper"]],
  ["(a)?b\\1", "", ["b", "ab", "aba"]],
  ["\\1(a)", "", ["aa", "a"]],
  ["(?<q>['\"]).*?\\k<q>", "g", ["say 'hi' and \"yo\" 'x\""]],
  ["(a)\\1", "i", ["aA", "Aa"]],
  ["(\\w+)\\s\\1", "i", ["Hello HELLO", "Hello World"]],
  ["(k)\\1", "i", ["kK"]],
  ["(a+)\\1", "", ["aaaa", "aaa"]],
  ["^(a+)\\1*$", "", ["aaaa", "aaab"]],
  ["(a)|\\1b", "", ["b"]],
  ["(?:(a)|b)\\1", "", ["aa", "ba", "b"]],
  ["\\k<a>(?<a>x)", "", ["x"]],
  ["(a)(?=\\1)", "", ["aa", "ab"]],
  ["(?<=(a))\\1", "", ["aa", "ab"]],
  ["(\\d{3})-\\1", "", ["123-123", "123-124"]],
  ["(?<first>\\w)\\w*\\k<first>", "g", ["abca xyzx dog"]],
  ["(.)\\1{2}", "", ["aaab", "abbb", "ab"]],
  ["(.)\\1+", "g", ["aabbbc"]],
  ["(a)(b)?\\2c", "", ["ac", "abbc"]],
  ["(.)\\1", "s", ["\n\n"]],
  ["(.)\\1", "", ["\n\n"]],
  ["(\\w+?)\\1", "", ["abab", "xyz"]],
  ["<(\\w+)>.*?</\\1>", "g", ["<b>x</b><i>y</i>"]],
  ["(?:(a)|b)*\\1", "", ["ab", "ba"]],
  ["((a)|b)+\\2", "", ["ab", "aba"]],
  ["(z)((a+)?(b+)?(c))*(?=$)", "", ["zaacbbbcac"]],
  ["(a|ab)(c|bcd)(d*)(?!x)", "", ["abcd"]],
  ["(\\w)(\\w)\\2\\1", "g", ["abba otto noon"]],
  ["(\\u00e9)\\1", "", ["éé"]],
  ["(\u{1F600})\\1", "u", ["\u{1F600}\u{1F600}"]],
  ["(\\d)\\10", "", ["1\b0", "10"]],
  ["(a)\\1", "y", ["aa", "xaa"]],
  ["(a)\\1", "gy", ["aaaab"]],
  // greedy and lazy around lookaround
  ["(a+?)(?=a)", "", ["aaa"]],
  ["(a+)(?=a)", "", ["aaa"]],
  ["(a*?)(?=b)", "", ["aab"]],
  ["^(\\w+?)(\\d*)(?=\\.)", "", ["file12.txt"]],
  ["(?:a|b)*?(?=c)", "", ["ababc"]],
  ["(?:a|b)+(?=b)", "", ["abab"]],
  ["a{2,3}?(?=a)", "", ["aaaa"]],
  ["a{2,}(?!a)", "g", ["aaaa a aa"]],
  // empty iterations
  ["(a*)*(?=b)", "", ["b", "aab"]],
  ["(a*)+(?=b)", "", ["b"]],
  ["(?:(?=a))*a", "", ["a"]],
  ["(a|)*(?=b)", "", ["aab"]],
  ["(?:a?)*?(?=b)", "", ["ab"]],
  ["(\\2?(a))*(?=$)", "", ["aaa"]],
  // flags
  ["(?<=a)b", "y", ["ab", "b"]],
  ["(?=a)a", "y", ["ab", "ba"]],
  ["a(?=b)", "gy", ["ababx"]],
  ["(?<!a)b", "g", ["ab bb"]],
  ["(?<=\\s)\\S+", "g", ["one two  three"]],
  ["\\w+(?=\\s|$)", "g", ["one two"]],
  ["(?<=[A-Z])[a-z]+", "gi", ["xAbc Def"]],
  ["[^]*(?=x)", "", ["ab\nx"]],
  ["(?=\\u{61})a", "u", ["a"]],
  ["(?<=\\x41)B", "", ["AB"]],
  ["(?<=\\cJ)a", "", ["\na"]],
  ["\\0(?=a)", "", ["\u0000a"]],
  // mixed
  ["(?<=foo)bar|baz", "", ["foobar", "baz", "xbar"]],
  ["(?!^)\\d", "g", ["123"]],
  ["(?<![\\w.])\\d+(?![\\w.])", "g", ["1 2.5 a3 44"]],
  ["(['\"])(?:(?!\\1).)*\\1", "g", ["'a\"b' \"c'd\""]],
  ["\\b(\\w+)\\s+\\1\\b", "gi", ["the the cat Cat sat", "no repeats"]],
  ["^(?:(?!ab).)*$", "", ["xxabxx", "xxaxbx"]],
  ["(?<=<(\\w+)>)[^<]*(?=</\\1>)", "g", ["<b>bold</b><i>it</b>"]],
];

// [pattern, flags, input, lastIndex]
const lastIndexCases = [
  ["(?<=a)b", "g", "abab", 2],
  ["(a)\\1", "y", "xxaa", 2],
  ["(?<=a)b", "y", "ab", 1],
  ["(?<=x)", "g", "xxx", 3],
  ["(?=b)", "y", "ab", 0],
  ["\\b(?=a)", "g", "a a", 1],
];

// [pattern, flags, input]
const splitCases = [
  ["(?<=,)", "", "a,b,c"],
  ["(?=[A-Z])", "", "helloWorldFoo"],
  ["(?<=a)(?=b)", "", "aabb"],
  ["(\\d)\\1", "", "x11y22z"],
  ["(?<=(a))", "", "aba"],
  ["(?=x)", "", ""],
];

// [pattern, flags] that are SyntaxErrors (messages from V8).
const errorCases = [
  ["(?<=a)*", ""],
  ["(?<!a){2}", ""],
  ["(?=a)*", "u"],
  ["(?!a)+", "u"],
  ["\\k<x>(?<y>a)", ""],
  ["(?<a>x)\\k<a", ""],
  ["(?<=a", ""],
  ["(a)\\2", "u"],
  ["(?<a>a)(?<a>b)\\1", ""],
  ["(?=a)|*", ""],
  ["(?!a)[", ""],
  ["(?<=a))", ""],
  ["(a)\\1{2,1}", ""],
  ["(?<=a)\\", ""],
  ["(?=a)(?<1>b)", ""],
];

const mode = process.argv[2] ?? "rows";
if (mode === "errors") {
  const out = [];
  for (const [pat, flags] of errorCases) {
    try {
      new RegExp(pat, flags);
      out.push(`        // ${rustStr(pat)} ${flags}: accepted`);
    } catch (e) {
      const message = e.message.replace(/^Invalid regular expression: \/.*\/[a-z]*: /s, "");
      out.push(`        (${rustStr(pat)}, ${rustStr(flags)}, ${rustStr(message)}),`);
    }
  }
  console.log(out.join("\n"));
  console.error(`${errorCases.length} error rows (${typeof Bun === "undefined" ? "V8" : "JavaScriptCore"})`);
} else {
  const out = ["const EXEC: &[ExecRow] = &["];
  let count = 0;
  for (const [pat, flags, inputs] of execCases) {
    for (const text of inputs) {
      const re = new RegExp(pat, flags);
      const m = re.exec(text);
      const exec = m ? `Some((${m.index}, ${groups(m)}))` : "None";
      const all = [...text.matchAll(new RegExp(pat, flags.includes("g") ? flags : flags + "g"))]
        .map((x) => `(${x.index}, ${groups(x)})`)
        .join(", ");
      const rep = text.replace(new RegExp(pat, flags), "[$&]");
      out.push(`    (${rustStr(pat)}, ${rustStr(flags)}, ${rustStr(text)}, ${exec}, &[${all}], ${rustStr(rep)}),`);
      count += 1;
    }
  }
  out.push("];", "", "const LAST_INDEX: &[LastIndexRow] = &[");
  for (const [pat, flags, text, lastIndex] of lastIndexCases) {
    const re = new RegExp(pat, flags);
    re.lastIndex = lastIndex;
    const m = re.exec(text);
    out.push(`    (${rustStr(pat)}, ${rustStr(flags)}, ${rustStr(text)}, ${lastIndex}, ${m ? `Some((${m.index}, ${groups(m)}))` : "None"}),`);
    count += 1;
  }
  out.push("];", "", "const SPLIT: &[SplitRow] = &[");
  for (const [pat, flags, text] of splitCases) {
    const pieces = text.split(new RegExp(pat, flags));
    out.push(`    (${rustStr(pat)}, ${rustStr(flags)}, ${rustStr(text)}, &[${pieces.map(opt).join(", ")}]),`);
    count += 1;
  }
  out.push("];");
  console.log(out.join("\n"));
  console.error(`${count} rows (${execCases.reduce((n, c) => n + c[2].length, 0)} exec, ${lastIndexCases.length} lastIndex, ${splitCases.length} split)`);
}
