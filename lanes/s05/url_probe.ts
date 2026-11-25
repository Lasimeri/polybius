// Observes `new URL(raw)` (bun) for the test vectors of crates/zc-shared/src/endpoint_hostname.rs.
// Run: ./x js lanes/s05/url_probe.ts
// Output is Rust source (array rows) to paste into the test module.

function rs(text: string): string {
  let out = '"';
  for (const ch of text) {
    const cp = ch.codePointAt(0)!;
    if (ch === "\\") out += "\\\\";
    else if (ch === '"') out += '\\"';
    else if (cp < 0x20 || cp >= 0x7f) out += `\\u{${cp.toString(16)}}`;
    else out += ch;
  }
  return out + '"';
}

const inputs = [
  "https://example.com",
  "https://example.com/",
  "HTTP://EXAMPLE.COM:80/A/./B/../C?x=1#h",
  "https://example.com:443/",
  "https://example.com:8443/project/opaque-canary?view=details#section",
  "http://user:pass@host/",
  "http://@host/",
  "http://:@host/",
  "http://user@/path",
  "http://us%40er:p%3Aw@host",
  "http://a:b@c:d@host/",
  "http://[::1]:8080/x",
  "http://[2001:DB8:0:0:0:0:0:1]/",
  "http://[::ffff:1.2.3.4]/",
  "http://[1:0:0:2:0:0:0:3]/",
  "http://[::1/",
  "http://[zz::1]/",
  "http://0x7f.1/",
  "http://127.1/",
  "http://2130706433/",
  "http://0177.0.0.1/",
  "http://1.2.3.256/",
  "http://1.2.3.4.5/",
  "http://example.com./",
  "http://EXAMPLE.com/Path",
  "http://exa%41mple.com/",
  "http://exa mple.com/",
  "http://ex%25ample.com/",
  "http://münchen.de/straße",
  "http://:80/",
  "http://host:/x",
  "http://host:0080/x",
  "http://host:65536/x",
  "http://host:abc/x",
  "http:example.com",
  "http:/example.com/a",
  "http:\\\\example.com\\a\\b",
  "http:///example.com/a",
  "http://",
  "http:",
  "https://example.com/%72eset/encoded-canary",
  "https://example.com/%invalid/opaque-canary",
  "https://example.com/a%2e/b/%2E%2e/c",
  "https://example.com/a^b`c{d}e|f\"g<h>i j",
  "https://example.com/../..",
  "https://example.com/a/..",
  "https://example.com/a/.",
  "https://example.com//a//b",
  "https://example.com/p?q=1 2&x#f g",
  "https://hooks.slack.com/services/T000/B000/slack-canary",
  "https://files.example.com/object-canary?X-Amz-Signature=signature-canary",
  "foo://Host/Path",
  "foo://host",
  "foo://host?x",
  "foo://host#x",
  "foo:///x",
  "foo://",
  "foo://:80/",
  "foo://host:80/x",
  "foo://us er@host/x",
  "foo://ho st/x",
  "foo://ho%41st/x",
  "foo://[::1]:9/x",
  "foo://host\\x",
  "foo:bar",
  "foo:/bar",
  "postgres://u:p@h:5432/db",
  "ftp://h/x y",
  "ftp://h:21/",
  "ws://h:80/",
  "wss://h:443/",
  "file:///etc/passwd",
  "file://host/x",
  "file://localhost/x",
  "file://user@host/x",
  "file:/x",
  "file:x",
  "mailto:a@b.c",
  "javascript:alert(1)",
  "not a url",
  "",
  "  https://example.com/x  ",
  "ht\ttp://exa\nmple.com/",
];

const special = new Set(["http:", "https:", "ftp:", "ws:", "wss:", "file:"]);
const rows: string[] = [];
const noAuthority: string[] = [];
const credentials: string[] = [];
const keyRows: string[] = [];
for (const input of inputs) {
  try {
    const url = new URL(input);
    const cleaned = input.replace(/[\t\n\r]/g, "").trim();
    const afterColon = cleaned.slice(cleaned.indexOf(":") + 1);
    if (!special.has(url.protocol) && !afterColon.startsWith("//")) {
      noAuthority.push(`${rs(input)},`);
      continue;
    }
    rows.push(`(${rs(input)}, Some((${rs(url.href)}, ${rs(url.hostname)}, ${rs(url.pathname)}))),`);
    if (url.username || url.password) {
      credentials.push(`(${rs(input)}, ${rs(url.username)}, ${rs(url.password)}),`);
    }
    const keys = [...url.searchParams.keys()];
    if (keys.length > 0) keyRows.push(`(${rs(input)}, &[${keys.map(rs).join(", ")}]),`);
  } catch {
    rows.push(`(${rs(input)}, None),`);
  }
}
console.log("// ROWS");
for (const row of rows) console.log(row);
console.log("// NO AUTHORITY");
for (const row of noAuthority) console.log(row);
console.log("// CREDENTIALS");
for (const row of credentials) console.log(row);
console.log("// KEYS");
for (const row of keyRows) console.log(row);
