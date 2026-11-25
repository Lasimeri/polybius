// Corpus probes for the string formats of zod 4.6.5 (f04): prints "<verdict> <input>" lines.
import { z } from "zod";

const verdict = (schema, input) => {
  const r = schema.safeParse(input);
  return r.success ? "OK " : "BAD";
};

const urls = [
  "http://localhost:3000/a?b=c#d", "https://user:pw@example.com", "http:example.com", "https:///path",
  "ftp://[::1]:21/", "http://192.168.0.1:80", "http://0x7f.1", "localhost:3000", "data:text/plain,hi",
  "ws://a.b", "custom://", "file:///tmp/x", "", "nope", "http://", "http://exa mple.com", "http://a.b:99999",
  "http://a.b:x", "http://256.1.1.1", "1http://a.b", "://a.b", "http://[::1", "http://a@", "http://a<b.com",
  "http://a.b:", "http://a.b:80", "https://例え.jp", "http://a_b.com", "http://a%20b.com", "http://a%zzb.com",
  "http://-a.com", "http://a..b", "http://1.2.3", "http://1.2.3.4.5", "http://999999999999", "http://0.0.0.0",
  "http://[1:2:3:4:5:6:7:8]", "http://[1::2]", "http://[::ffff:1.2.3.4]", "http://[1:2:3:4:5:6:7:8:9]", "http://[g::1]",
  "mailto:a@b", "javascript:alert(1)", "a:", "a+b.c-d:x", "foo://bar baz", "foo://b@r", "foo://:80", "foo://a:b@",
  "http://a b", "  http://a.b  ", "http://a.b\n", "ht\ttp://a.b", "HTTP://A.B", "http://[::1]:99999", "file://host/x",
  "file://ho st/x", "file:", "http://a.b/ c", "http://user@:80", "http://:80", "https://a.b#frag ment",
  "tel:+1234", "urn:isbn:0451450523", "http://a.b\\c", "http:\\\\a.b", "http://a.b^c", "http://a|b",
  "git+ssh://git@github.com/a/b.git", "http://localhost", "http://a.b?q=1", "//a.b", "/path", "http://a.b:0",
  "http://a.b:65535", "http://a.b:65536", "http://0xGG", "http://1.2.3.256", "http://4294967296", "http://4294967295",
];
for (const u of urls) console.log("url", verdict(z.string().url(), u), JSON.stringify(u), JSON.stringify(z.string().url().safeParse(u).data));

const uuids = [
  "123e4567-e89b-42d3-a456-426614174000", "123E4567-E89B-42D3-A456-426614174000", "00000000-0000-0000-0000-000000000000",
  "ffffffff-ffff-ffff-ffff-ffffffffffff", "123e4567-e89b-02d3-a456-426614174000", "123e4567-e89b-92d3-a456-426614174000",
  "123e4567-e89b-42d3-c456-426614174000", "123e4567e89b42d3a456426614174000", "123e4567-e89b-42d3-a456-42661417400",
  "g23e4567-e89b-42d3-a456-426614174000", "", "123e4567-e89b-42d3-a456-4266141740000", " 123e4567-e89b-42d3-a456-426614174000",
  "123e4567-e89b-42d3-a456-426614174000\n", "019b1e1a-3c5d-7a1b-8c2d-123456789abc",
];
for (const u of uuids) console.log("uuid", verdict(z.string().uuid(), u), JSON.stringify(u), "v4", verdict(z.string().uuidv4(), u), "v7", verdict(z.string().uuidv7(), u));

const emails = ["a@b.co", "a@b", "a.b@c.de", "a..b@c.de", ".a@b.co", "a.@b.co", "a@b.c", "a@-b.co", "a@b-.co", "a@b.co.", "a b@c.de",
  "a+b@c.de", "a'b@c.de", "a'@c.de", "a@b.c0", "a@b.cc1", "a@b_c.de", "a@@b.de", "@b.de", "a@.de", "ü@b.de", "a@b.dé", "A@B.DE", "a@b..de", "a@1.22"];
for (const u of emails) console.log("email", verdict(z.string().email(), u), JSON.stringify(u));

const dts = ["2026-01-31T10:20:30Z", "2026-01-31T10:20:30.123Z", "2026-01-31T10:20:30.Z", "2026-01-31T10:20Z", "2026-01-31T10:20:30+02:00",
  "2026-01-31T10:20:30", "2026-02-29T10:20:30Z", "2024-02-29T10:20:30Z", "2026-13-01T10:20:30Z", "2026-00-10T10:20:30Z",
  "2026-04-31T10:20:30Z", "2026-01-31T24:00:00Z", "2026-01-31T23:59:59Z", "2026-01-31t10:20:30Z", "2026-01-31 10:20:30Z", "2026-1-31T10:20:30Z",
  "2100-02-29T10:20:30Z", "2000-02-29T10:20:30Z", "2026-01-31T10:20:30z", "2026-01-31T10:20:30+0200", "2026-01-31T10:20:30-07:00", "2026-01-31", "",
  "2026-01-31T10:20:60Z", "2026-01-31T10:60:00Z"];
for (const u of dts) console.log("datetime", verdict(z.string().datetime(), u), "offset", verdict(z.string().datetime({ offset: true }), u), "local", verdict(z.string().datetime({ local: true }), u), "p3", verdict(z.string().datetime({ precision: 3 }), u), JSON.stringify(u));

const misc = [
  ["ipv4", z.string().ipv4(), ["1.2.3.4", "01.2.3.4", "1.2.3", "256.1.1.1", "1.2.3.4.5", "0.0.0.0", "255.255.255.255"]],
  ["ipv6", z.string().ipv6(), ["::1", "1::", "1:2:3:4:5:6:7:8", "1:2:3:4:5:6:7", "::", "::ffff:1.2.3.4", "g::1", "1::2::3", "fe80::1%eth0"]],
  ["nanoid", z.string().nanoid(), ["V1StGXR8_Z5jdHi6B-myT", "short", "V1StGXR8_Z5jdHi6B-my!"]],
  ["base64", z.string().base64(), ["", "aGk=", "aGk", "aGVsbG8=", "a", "aGVs bG8="]],
  ["base64url", z.string().base64url(), ["aGk", "aGk=", "a-_b", "a", ""]],
  ["date", z.string().date(), ["2026-01-31", "2026-02-29", "2024-02-29", "2026-1-1", "2026-01-31T00:00:00Z"]],
  ["time", z.string().time(), ["10:20", "10:20:30", "10:20:30.5", "24:00", "10:20:30Z", "1:20"]],
  ["guid", z.string().guid(), ["123e4567-e89b-12d3-a456-426614174000", "123e4567-e89b-12d3-a456", "zzzzzzzz-e89b-12d3-a456-426614174000"]],
  ["e164", z.string().e164(), ["+14155552671", "14155552671", "+0123456789", "+123456"]],
  ["cuid2", z.string().cuid2(), ["tz4a98xxat96iws9zmbrgj3a", "ABC", ""]],
  ["ulid", z.string().ulid(), ["01ARZ3NDEKTSV4RRFFQ69G5FAV", "01ARZ3NDEKTSV4RRFFQ69G5FAU", "short"]],
];
for (const [name, schema, inputs] of misc) for (const u of inputs) console.log(name, verdict(schema, u), JSON.stringify(u));

const issue = (schema, input) => JSON.stringify(schema.safeParse(input).error?.issues);
console.log("pattern date", issue(z.string().date(), "x"));
console.log("pattern time", issue(z.string().time(), "x"));
console.log("pattern dt local p3", issue(z.string().datetime({ local: true, offset: true, precision: 3 }), "x"));
console.log("pattern ipv4", issue(z.string().ipv4(), "x"));
console.log("pattern uuidv4", issue(z.string().uuidv4(), "x"));
console.log("pattern guid", issue(z.string().guid(), "x"));
console.log("pattern base64", issue(z.string().base64(), "!"));
console.log("pattern nanoid", issue(z.string().nanoid(), "!"));
