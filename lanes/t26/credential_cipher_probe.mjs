// Rows of packages/services/src/credential/providers/credentialCipherProvider.ts for
// crates/zc-services/src/credential/providers/credential_cipher_provider.rs.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/credential_cipher_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/credential_cipher_probe.mjs record
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/credential_cipher_probe.mjs check TEXT
//
// The original's `node:os` is replaced, for this one file, by a home, a platform and a user name of
// this probe's own invention; the environment is handed in. No credential file is read or written.
// `check` hands a text that the port wrote (identity `configured`) to the original.
import { createCipheriv, createHash } from "node:crypto";
import { existsSync, writeFileSync } from "node:fs";
import { registerHooks } from "node:module";
import os from "node:os";

await import("../t23/node_ts_hooks.mjs");
const FAKE_OS = `data:text/javascript,${encodeURIComponent(`
  export const homedir = () => globalThis.invented.home;
  export const platform = () => globalThis.invented.platform;
  export const userInfo = () => {
    if (globalThis.invented.user === null) throw new Error("no such user");
    return { username: globalThis.invented.user };
  };
`)}`;
registerHooks({
  resolve(specifier, context, next) {
    if (specifier === "node:os" && context.parentURL?.endsWith("/credentialCipherProvider.ts")) {
      return { url: FAKE_OS, shortCircuit: true };
    }
    return next(specifier, context);
  },
});
const SERVICES = "/path/to/polybius-dev/ref/ZCodium-build/packages/services/src";
const { createCredentialCipherProvider } = await import(
  `${SERVICES}/credential/providers/credentialCipherProvider.ts`
);

const world = { home: "/invented/home", platform: "linux", user: "invented-user" };
const identities = {
  configured: { ...world, secret: "invented-secret" },
  "configured-other-world": { home: "/other/home", platform: "darwin", user: null, secret: "invented-secret" },
  "configured-blanks": { ...world, secret: " invented-secret " },
  "configured-non-ascii": { ...world, secret: "s\u00e9cret-\u5bc6" },
  fallback: { ...world, secret: null },
  "fallback-empty-secret": { ...world, secret: "" },
  "fallback-other-home": { ...world, home: "/invented/ho me-\u00e9", secret: null },
  "fallback-other-platform": { ...world, platform: "win32", secret: null },
  "fallback-other-user": { ...world, user: "second-user", secret: null },
  "fallback-user-empty": { ...world, user: "", secret: null },
  "fallback-user-unknown": { ...world, user: null, secret: null },
};
const provider = (name) => {
  const { secret, ...invented } = identities[name];
  globalThis.invented = invented;
  return createCredentialCipherProvider({ env: secret === null ? {} : { ZCODE_CREDENTIAL_SECRET: secret } });
};

const answer = (act) => {
  try {
    return { answer: act() };
  } catch (error) {
    return { error: { name: error.name, code: error.code, message: error.message } };
  }
};
const encryptRow = (identity, plain) => {
  const cipher = provider(identity);
  const stored = cipher.encrypt(plain);
  return { kind: "encrypt", identity, plain, stored, back: cipher.decrypt(stored) };
};
const decryptRow = (name, stored, identity = "configured") => ({
  kind: "decrypt",
  case: name,
  identity,
  stored,
  ...answer(() => provider(identity).decrypt(stored)),
});

const PREFIX = "enc:v1:";
const NONCE = Buffer.from("000102030405060708090a0b", "hex");
// The original's form over bytes that need not be UTF-8, with a nonce and a key of our own.
const seal = (bytes, secret = "invented-secret", nonce = NONCE) => {
  const cipher = createCipheriv("aes-256-gcm", createHash("sha256").update(secret).digest(), nonce);
  const data = Buffer.concat([cipher.update(bytes), cipher.final()]);
  return [nonce, cipher.getAuthTag(), data].map((part) => part.toString("base64url"));
};
const join = (parts) => PREFIX + parts.join(".");
const flip = (text) => {
  const bytes = Buffer.from(text, "base64url");
  bytes[0] ^= 1;
  return bytes.toString("base64url");
};
const size = (bytes) => Buffer.alloc(bytes, 7).toString("base64url");

const PLAIN = {
  empty: "",
  short: "hello",
  sixteen: "0123456789abcdef",
  long: "0123456789 abcdefghij ".repeat(20),
  lines: "a\nb\r\n\u0000c\t",
  "non-ascii": "\u00fc \u5bc6\u94a5 \u{1d11e}",
  "looks-stored": "enc:v1:a.b.c",
};

const rowsOf = {
  small: () => [encryptRow("configured", ""), encryptRow("fallback", "hello"), decryptRow("plain", "old value"),
    decryptRow("two-parts", `${PREFIX}a.b`)],
  record: () => {
    const [iv, tag, data] = seal("hello");
    const nonAscii = seal("\u5bc6\u94a5 and more text for both signs of the alphabet \u00ff\u00fe");
    const standard = (part) => part.replaceAll("-", "+").replaceAll("_", "/");
    return [
      ...Object.values(PLAIN).map((plain) => encryptRow("configured", plain)),
      ...Object.keys(identities).slice(1).flatMap((name) => ["", "hello"].map((plain) => encryptRow(name, plain))),
      decryptRow("no-prefix", "old value"),
      decryptRow("no-prefix-empty", ""),
      decryptRow("no-prefix-upper-case", `ENC:v1:${iv}.${tag}.${data}`),
      decryptRow("no-prefix-other-version", `enc:v2:${iv}.${tag}.${data}`),
      decryptRow("no-prefix-blank-before", ` ${join([iv, tag, data])}`),
      decryptRow("whole", join([iv, tag, data])),
      decryptRow("prefix-alone", PREFIX),
      decryptRow("one-part", join([iv])),
      decryptRow("two-parts", join([iv, tag])),
      decryptRow("four-parts", join([iv, tag, data, data])),
      decryptRow("four-parts-last-empty", join([iv, tag, data, ""])),
      decryptRow("first-empty", join(["", tag, data])),
      decryptRow("second-empty", join([iv, "", data])),
      decryptRow("third-empty-of-an-empty-text", join(seal(""))),
      decryptRow("third-empty-of-another-text", join([iv, tag, ""])),
      ...[1, 11, 13, 16].map((bytes) => decryptRow(`nonce-of-${bytes}`, join([size(bytes), tag, data]))),
      ...[1, 12, 15, 17].map((bytes) => decryptRow(`tag-of-${bytes}`, join([iv, size(bytes), data]))),
      decryptRow("nonce-and-tag-too-short", join([size(3), size(3), data])),
      decryptRow("nonce-without-a-sign-of-the-alphabet", join(["!!!!", tag, data])),
      decryptRow("other-key", join([iv, tag, data]), "configured-blanks"),
      decryptRow("other-key-fallback", join([iv, tag, data]), "fallback"),
      decryptRow("nonce-damaged", join([flip(iv), tag, data])),
      decryptRow("tag-damaged", join([iv, flip(tag), data])),
      decryptRow("data-damaged", join([iv, tag, flip(data)])),
      decryptRow("data-longer", join([iv, tag, `${data}AAAA`])),
      decryptRow("standard-alphabet", join(nonAscii.map(standard))),
      decryptRow("url-alphabet", join(nonAscii)),
      decryptRow("padded", join([iv, `${tag}==`, `${data}=`])),
      decryptRow("line-end-after", `${join([iv, tag, data])}\n`),
      decryptRow("blank-inside", join([iv, `${tag.slice(0, 5)} ${tag.slice(5)}`, data])),
      decryptRow("foreign-signs-inside", join([`!${iv}`, tag, `${data.slice(0, 2)}*${data.slice(2)}`])),
      decryptRow("text-is-no-utf-8", join(seal(Buffer.from([0x61, 0xff, 0xfe, 0x62])))),
      decryptRow("text-is-cut-in-a-sign", join(seal(Buffer.from([0x61, 0xe5, 0xaf, 0x62, 0xf0, 0x9d, 0x84])))),
      decryptRow("text-begins-with-a-byte-order-mark", join(seal(Buffer.from([0xef, 0xbb, 0xbf, 0x61])))),
    ];
  },
};

const mode = process.argv[2];
if (mode === "check") {
  console.log(JSON.stringify(decryptRow("of-the-port", process.argv[3])));
} else {
  const rows = [{ kind: "meta", node: process.version, identities }, ...rowsOf[mode]()];
  const text = `${rows
    .map((row) => JSON.stringify(row))
    .join("\n")
    .replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`)}\n`;
  if (mode === "record") {
    const record = new URL("./credential_cipher_probe.out", import.meta.url);
    if (existsSync(record)) throw new Error("the record stands and is not rewritten");
    writeFileSync(record, text);
  }
  const hits = (name) => text.split(name).length - 1;
  const count = (kind) => rows.filter((row) => row.kind === kind).length;
  console.log(
    `rows ${rows.length}, encrypt ${count("encrypt")}, decrypt ${count("decrypt")}, ` +
      `errors ${rows.filter((row) => row.error).length}, ` +
      `not read back ${rows.filter((row) => row.kind === "encrypt" && row.back !== row.plain).length}, ` +
      `hits of the machine's user name ${hits(os.userInfo().username)}, host name ${hits(os.hostname())}`,
  );
  if (mode === "small") console.log(rows.slice(1).map((row) => JSON.stringify(row)).join("\n"));
}
