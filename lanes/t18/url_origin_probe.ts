// Lane t18: `new URL(text).origin` for blob URLs and their neighbours. No browser, no network:
// every address is only a text. One JSON object per line, ASCII.
// Run: HOME=$PWD/lanes/t18/scratch/home ./x js lanes/t18/url_origin_probe.ts
import "./home_guard.ts";
import { writeFileSync } from "node:fs";

const texts = [
  "blob:http://example.test/x",
  "blob:https://example.test/x",
  "blob:http://example.test:8080/x",
  "blob:http://example.test:80/x",
  "blob:https://example.test:443/x",
  "blob:https://user:pw@example.test/x",
  "blob:HTTP://EXAMPLE.test/x",
  "BLOB:http://example.test/x",
  "blob:http://example.test",
  "blob:http://example.test/x?q=1#h",
  "blob:http:example.test/x",
  "blob: http://example.test/x",
  "blob:http://[::1]:3000/x",
  "blob:http://127.1/x",
  "blob:ftp://example.test/x",
  "blob:ws://example.test/x",
  "blob:wss://example.test/x",
  "blob:file:///a/b",
  "blob:foo://example.test/x",
  "blob:blob:http://example.test/x",
  "blob:data:text/plain,x",
  "blob:mailto:a@b.test",
  "blob:null/x",
  "blob:opaque",
  "blob:",
  "blob:/a/b",
  "blob://example.test/x",
  "blob:http://",
  "blob:http://example.test:99999/x",
  "http://example.test/x",
  "https://example.test:8443/x",
  "ftp://example.test/x",
  "ws://example.test/x",
  "file:///a/b",
  "foo:http://example.test/x",
  "data:text/plain,x",
  "about:blank",
];
const lines = texts.map((url) => JSON.stringify({ kind: "origin", url, origin: new URL(url).origin }));
writeFileSync(`${import.meta.dir}/url_origin_probe.out`, `${lines.join("\n")}\n`);
console.log(`url_origin_probe: ${lines.length} lines`);
