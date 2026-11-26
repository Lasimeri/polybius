// Observes WHATWG URL behaviour (as implemented by bun) for the test vectors of crates/zc-net/src/url.rs.
// Run: bun lanes/f08/url_probe.mjs [hrefs|components|pairs|percent]
// Output is Rust source (array literals) to paste into the test module.

function rs(text) {
  let out = '"';
  for (const ch of text) {
    const cp = ch.codePointAt(0);
    if (ch === "\\") out += "\\\\";
    else if (ch === '"') out += '\\"';
    else if (cp < 0x20 || cp >= 0x7f) out += `\\u{${cp.toString(16)}}`;
    else out += ch;
  }
  return out + '"';
}

const BASE = "http://example.com/a/b/c?q#f";

const hrefCases = [
  // absolute special URLs
  ["http://example.com", null],
  ["HTTP://EXAMPLE.COM:80/A/./B/../C?x=1#h", null],
  ["https://example.com:443/", null],
  ["https://example.com:8443", null],
  ["http://user:pa ss@host/", null],
  ["http://us%40er:p%3Aw@host", null],
  ["http://@host/", null],
  ["http://:@host/", null],
  ["http://a:b@c:d@host/", null],
  ["http://user@host", null],
  ["http://user:@host", null],
  ["http://127.0.0.1:11434/v1/chat/completions", null],
  ["http://localhost:3000", null],
  ["https://api.anthropic.com/v1/messages", null],
  ["https://api.openai.com/v1/chat/completions?stream=true", null],
  // IPv6
  ["http://[::1]:8080/x", null],
  ["http://[2001:DB8:0:0:0:0:0:1]/", null],
  ["http://[::ffff:1.2.3.4]/", null],
  ["http://[1:0:0:2:0:0:0:3]/", null],
  ["http://[::]/", null],
  ["http://[1::]/", null],
  ["http://[::1/", null],
  ["http://[zz::1]/", null],
  // IPv4 forms
  ["http://0x7f.1/", null],
  ["http://127.1/", null],
  ["http://2130706433/", null],
  ["http://0177.0.0.1/", null],
  ["http://1.2.3.256/", null],
  ["http://1.2.3/", null],
  ["http://256.1/", null],
  ["http://1.2.3.4.5/", null],
  ["http://1.2.3.4./", null],
  ["http://0x/", null],
  ["http://example.1/", null],
  ["http://1.2.3.x/", null],
  // hosts
  ["http://exa mple.com", null],
  ["http://exa%41mple.com", null],
  ["http://ex<ample/", null],
  ["http://münchen.de/", null],
  ["http://EXAMPLE.com./", null],
  ["http://a_b.example.com/", null],
  ["http://%00/", null],
  ["http:///example.com", null],
  ["http:example.com", null],
  ["https:/example.com", null],
  ["http:\\\\example.com\\a\\b", null],
  ["http://", null],
  ["http://?x", null],
  ["http:", null],
  // ports
  ["http://example.com:/", null],
  ["http://example.com:99999", null],
  ["http://example.com:65535/", null],
  ["http://example.com:65536/", null],
  ["http://example.com:abc", null],
  ["http://example.com:0080/", null],
  ["http://example.com:0/", null],
  ["ws://h:80/p", null],
  ["wss://h:443/p", null],
  ["ws://h:443/p", null],
  // paths
  ["http://h/a b/c d", null],
  ["http://h/%7Efoo/%zz", null],
  ["http://h/a/b/../../../c", null],
  ["http://h/a/%2e%2E/b", null],
  ["http://h/a/.", null],
  ["http://h/a/..", null],
  ["http://h//a//b", null],
  ["http://h/é", null],
  ["http://h/a|b", null],
  ["http://h/{x}", null],
  ["http://h/a\\b", null],
  ["http://h/a%2Fb", null],
  ["http://h/./a", null],
  ["http://h/..", null],
  // query and fragment
  ["http://h/a?b c=d e#f g", null],
  ["http://h/?q='x'", null],
  ["http://h/#a`b", null],
  ["http://h?x=1", null],
  ["http://h#frag", null],
  ["http://h/?#", null],
  ["http://h/?", null],
  ["http://h/#", null],
  ["http://a.com/path?query=%7B%22a%22%3A1%7D", null],
  ["http://h/?a=b&c=%zz&d=é", null],
  ["http://h/p?x=<>\"", null],
  // control characters and spaces around
  ["ht\ttp://exa\nmple.com/", null],
  ["  http://a/  ", null],
  ["\u0001http://a/\u0002", null],
  ["http://a/\tb\n", null],
  // missing or bad scheme
  ["1http://x", null],
  ["://x", null],
  ["http//x", null],
  ["", null],
  ["example.com", null],
  ["/path", null],
  // non-special schemes
  ["foo://bar/baz?x#y", null],
  ["foo:bar", null],
  ["mailto:a@b.c", null],
  ["data:text/plain,hi there", null],
  ["foo://", null],
  ["foo:///x", null],
  ["foo://Host:80/", null],
  ["zcode://oauth/callback?code=1&state=2", null],
  ["javascript:alert(1)", null],
  ["foo:/a/../b", null],
  ["foo://h/a/../b/./c", null],
  ["foo://h/a b", null],
  ["foo:a b", null],
  ["foo://h/?q='x'", null],
  ["foo://ho st/", null],
  // file
  ["file:///a/b", null],
  ["file://host/a", null],
  ["file:///a/../b", null],
  ["file:/a", null],
  ["file:a", null],
  ["file://localhost/a", null],
  ["file:///a%20b/c d", null],
  ["file://", null],
  ["file:///", null],
  // relative to a special base
  ["", BASE],
  ["d", BASE],
  ["./d", BASE],
  ["../d", BASE],
  ["../../d", BASE],
  ["../../../d", BASE],
  ["/d", BASE],
  ["//other.com/d", BASE],
  ["?n", BASE],
  ["#n", BASE],
  ["?n#m", BASE],
  ["http:d", BASE],
  ["http:/d", BASE],
  ["http://x.com", BASE],
  ["https:d", BASE],
  ["mailto:x", BASE],
  ["  d  ", BASE],
  ["d?x#y", BASE],
  ["d/", BASE],
  [".", BASE],
  ["..", BASE],
  ["./", BASE],
  ["../", BASE],
  ["\\d", BASE],
  ["//", BASE],
  ["///d", BASE],
  ["//u:p@h:81/x", BASE],
  ["a b", BASE],
  ["d/../e", BASE],
  ["%2e%2e/d", BASE],
  ["http://example.com", "https://other/"],
  ["a", "http://example.com"],
  ["../a", "http://example.com"],
  ["?x", "http://example.com"],
  ["a", "http://example.com/"],
  ["x", "http://example.com/dir/"],
  ["x", "http://example.com/dir"],
  ["/v1/messages", "https://api.example.com/anthropic"],
  ["v1/messages", "https://api.example.com/anthropic/"],
  ["http://[::1]:3/x", BASE],
  // opaque base
  ["#x", "mailto:a@b"],
  ["c", "mailto:a@b"],
  ["", "mailto:a@b"],
  // file base
  ["d", "file:///a/b/c"],
  ["/d", "file:///a/b/c"],
  ["//h/d", "file:///a/b/c"],
  ["../d", "file:///a/b/c"],
  ["?x", "file:///a/b/c"],
  ["file:d", "file:///a/b/c"],
  // non-special bases
  ["c", "foo://host/a/b"],
  ["/c", "foo://host/a/b"],
  ["//h2/c", "foo://host/a/b"],
  ["../c", "foo://host/a/b"],
  ["c", "foo:/a/b"],
  ["?q", "foo://host/a/b"],
  ["c", "foo://host"],
];

const componentCases = [
  "https://user:pass@Example.COM:8443/p/a/t/h?query=1&b=2#frag",
  "http://127.0.0.1:11434/v1/chat/completions",
  "http://[::1]:8080/x?y",
  "https://api.anthropic.com",
  "http://h/?",
  "http://h/#",
  "http://h/?#",
  "ws://h:80/s",
  "wss://h:444/s",
  "file:///etc/hosts",
  "file://host/etc",
  "foo://bar:81/baz?x#y",
  "mailto:a@b.c?subject=x",
  "http://a:b@c/",
  "http://%75ser:%70w@h/",
  "zcode://oauth/callback?code=1",
];

const pairCases = [
  [["a b", "c&d"]],
  [["é", "~*'()!"]],
  [["k", ""], ["", "v"]],
  [["a", "1"], ["a", "2"]],
  [["x", "a=b"], ["y", "100%"]],
  [["sp", "a b+c"]],
  [["nl", "a\nb"]],
  [["u", "\u{1F600}"]],
];

const parseCases = [
  "a=1&b=2",
  "a=1&a=2&a",
  "?a=1",
  "a+b=c%20d",
  "%zz=1&b=%",
  "=v&&k=",
  "a=b=c",
  "é=%C3%A9",
  "x=%F0%9F%98%80",
  "bad=%FF%FE",
  "a=1;b=2",
];

const percentCases = [
  "abc",
  "a b",
  "éè",
  "a/b?c=d&e#f",
  "~!*'()-_.",
  "\u{1F600}",
  "100%",
  "a+b",
  ";,/?:@&=+$#",
  "[]{}|\\^`\"<>",
];

const decodeCases = ["a%20b", "%C3%A9", "%zz", "%", "%E0%A4%A", "%F0%9F%98%80", "a+b", "%FF", "%41%42"];

const extraCases = [
  ["http://h/a^b", null],
  ["http://h/a'b", null],
  ["http://h/?a'b", null],
  ["foo://h/?a'b", null],
  ["http://u^|:p;=@h/", null],
  ["http://h/#a^b|c", null],
  ["http://h/a%2fb", null],
  ["http://h/\u007f", null],
  ["http://h/a$b&c=d+e,f;g@h:i", null],
  ["http://usér:päss@h/", null],
  ["http://h/é?é#é", null],
  ["foo://héllo/", null],
  ["http://HÉLLO.example/", null],
  ["http://例え.jp/", null],
  ["http://a.b.c.d.e.f/", null],
  ["http://[::1]:80/", null],
  ["http://[0:0:0:0:0:0:0:0]/", null],
  ["http://[1:2:3:4:5:6:7:8]/", null],
  ["http://[1:0:0:0:0:0:0:8]/", null],
  ["http://[0:0:1:0:0:0:0:8]/", null],
  ["http://[::ffff:0:1]/", null],
  ["http://[1:2:3:4:5:6:1.2.3.4]/", null],
  ["http://[1::2::3]/", null],
  ["http://[12345::]/", null],
  ["http://h:80:80/", null],
  ["http://h:8 0/", null],
  ["http://:80/", null],
  ["http://u@/", null],
  ["http://[::1]x/", null],
  ["http://[::1]:x/", null],
  ["http://exa­ple.com/", null],
  ["http://ex%61mple.com/%61", null],
  ["http://ex%2Fample.com/", null],
  ["http://%E4%BE%8B.jp/", null],
  ["http://h/a b?c d#e f", null],
  ["http://h/?a#b#c", null],
  ["http://h/?a?b", null],
  ["http://h#a?b", null],
  ["HtTp://H/", null],
  ["http://h/%41%7e", null],
  ["http://h/a/b/%2E", null],
  ["http://h/a/b/%2e%2e/c", null],
  ["http://h/a/b/.%2e/c", null],
  ["http://h/a/b/%2e./c", null],
  ["http://h/a/b/.../c", null],
  ["http://h/a/b/.a/c", null],
  ["http://h/a/b/..a/c", null],
];

const mode = process.argv[2] ?? "hrefs";

function tryUrl(input, base) {
  try {
    return base === null ? new URL(input) : new URL(input, base);
  } catch {
    return null;
  }
}

if (mode === "hrefs" || mode === "extra") {
  for (const [input, base] of mode === "extra" ? extraCases : hrefCases) {
    const url = tryUrl(input, base);
    const expected = url === null ? "None" : `Some(${rs(url.href)})`;
    const baseText = base === null ? "None" : `Some(${rs(base)})`;
    console.log(`        (${rs(input)}, ${baseText}, ${expected}),`);
  }
} else if (mode === "components") {
  for (const input of componentCases) {
    const url = new URL(input);
    const fields = [
      url.protocol,
      url.username,
      url.password,
      url.hostname,
      url.port,
      url.pathname,
      url.search,
      url.hash,
      url.origin,
      url.host,
    ];
    console.log(`        (${rs(input)}, [${fields.map(rs).join(", ")}]),`);
  }
} else if (mode === "pairs") {
  for (const pairs of pairCases) {
    const text = new URLSearchParams(pairs).toString();
    const list = pairs.map(([k, v]) => `(${rs(k)}, ${rs(v)})`).join(", ");
    console.log(`        (&[${list}][..], ${rs(text)}),`);
  }
  for (const text of parseCases) {
    const pairs = [...new URLSearchParams(text)];
    const list = pairs.map(([k, v]) => `(${rs(k)}, ${rs(v)})`).join(", ");
    console.log(`        (${rs(text)}, &[${list}][..]),`);
  }
} else if (mode === "percent") {
  for (const text of percentCases) {
    console.log(`        (${rs(text)}, ${rs(encodeURIComponent(text))}, ${rs(encodeURI(text))}),`);
  }
  for (const text of decodeCases) {
    let decoded = "None";
    try {
      decoded = `Some(${rs(decodeURIComponent(text))})`;
    } catch {
      decoded = "None";
    }
    console.log(`        (${rs(text)}, ${decoded}),`);
  }
}
