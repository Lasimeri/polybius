// What the original's auth/credential-cipher.ts, shared-credentials.ts, localhost-callback.ts
// and browser.ts answer. Every file lives in a scratch directory; no browser is started (the
// spawn function is a fake).
// Run: ./x js lanes/t22/auth_probe.ts
import { mkdirSync, readFileSync, statSync, writeFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { EventEmitter } from "node:events";
const SRC = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/adapters/src/auth";
const { createZCodeCredentialCipher, isEncryptedZCodeCredentialValue } = await import(`${SRC}/credential-cipher.ts`);
const { createSharedZCodeCredentialStore, resolveSharedZCodeCredentialsPath, loadSharedZCodeCredentialSync } = await import(`${SRC}/shared-credentials.ts`);
const { createLocalhostOAuthCallbackServer } = await import(`${SRC}/localhost-callback.ts`);
const { openUrlInBrowser } = await import(`${SRC}/browser.ts`);

const out = (k: string, n: string, v: unknown) => console.log(`${k}\t${n}\t${JSON.stringify(v ?? null)}`);
const err = async (f: () => unknown) => { try { return { ok: await f() }; } catch (e) { return { error: (e as Error).message }; } };
const base = join("/path/to/polybius-dev/Rust-Port/lanes/t22/scratch", `auth-probe-${process.pid}`);
mkdirSync(base, { recursive: true });
const env = { ZCODE_CREDENTIAL_SECRET: "  probe-secret  " };

// cipher
const c = createZCodeCredentialCipher({ env });
const enc = c.encrypt("hello \u00e9");
const parts = enc.slice(7).split(".");
out("cipher", "shape", { prefix: enc.slice(0, 7), lens: parts.map((p: string) => p.length) });
out("cipher", "roundtrip", c.decrypt(enc));
out("cipher", "plain passes", c.decrypt("plain"));
out("cipher", "is encrypted", [isEncryptedZCodeCredentialValue(enc), isEncryptedZCodeCredentialValue("x")]);
// a fixed ciphertext of "fixed value" under secret "probe-secret": IV and data are random, so
// the row keeps one sample for the Rust decrypt test
out("cipher", "sample", enc);
out("cipher", "bad format", await err(() => c.decrypt("enc:v1:a.b")));
out("cipher", "bad iv", await err(() => c.decrypt("enc:v1:AAAA.AAAAAAAAAAAAAAAAAAAAAA.AAAA")));
out("cipher", "bad tag", await err(() => c.decrypt("enc:v1:AAAAAAAAAAAAAAAA.AAAA.AAAA")));
out("cipher", "mismatch", await err(() => createZCodeCredentialCipher({ env: { ZCODE_CREDENTIAL_SECRET: "other" } }).decrypt(enc)));
out("cipher", "empty secret falls back", await err(() => createZCodeCredentialCipher({ env: { ZCODE_CREDENTIAL_SECRET: "  " } }).decrypt(enc)));

// store
const home = join(base, "home");
out("store", "path baseDir", resolveSharedZCodeCredentialsPath({ baseDir: home, env: {} }).slice(base.length));
out("store", "path env", resolveSharedZCodeCredentialsPath({ env: { ZCODE_DATA_BASE_DIR: home } }).slice(base.length));
out("store", "path filePath", resolveSharedZCodeCredentialsPath({ filePath: join(home, "a", "..", "f.json"), env: {} }).slice(base.length));
const s = createSharedZCodeCredentialStore({ baseDir: home, env });
out("store", "load missing file", await s.load("k"));
await s.saveMany({ " k1 ": "v1", k2: "v2" });
const raw = readFileSync(s.filePath, "utf-8");
const parsed = JSON.parse(raw);
out("store", "file keys", Object.keys(parsed));
out("store", "file mode", (statSync(s.filePath).mode & 0o777).toString(8));
out("store", "dir mode", (statSync(join(home, ".zcodium", "v2")).mode & 0o777).toString(8));
out("store", "file text shape", raw.replace(/"enc:v1:[^"]*"/g, '"E"'));
out("store", "values encrypted", Object.values(parsed).map((v) => (v as string).startsWith("enc:v1:")));
out("store", "load", await s.load("k1 "));
out("store", "loadMany", await s.loadMany(["k1", "k3"]));
out("store", "deleteIfValues", await s.deleteIfValues({ k1: "no", k2: "v2" }));
out("store", "deleteIfValues empty", await s.deleteIfValues({}));
await s.save("g", "gv");
await s.save("a", "av");
out("store", "deleteManyIfValue wrong", await s.deleteManyIfValue("g", "x", ["a"]));
out("store", "deleteManyIfValue right", await s.deleteManyIfValue("g", "gv", ["g", "a", "missing"]));
out("store", "after", await s.loadMany(["k1", "k2", "g", "a"]));
out("store", "deleteIfValue", [await s.deleteIfValue("k1", "v1"), await s.deleteIfValue("k1", "v1")]);
await s.save("r1", "x"); await s.save("r2", "y");
await s.saveReplacing("r1", "z", ["r1", "r2"]);
out("store", "saveReplacing", await s.loadMany(["r1", "r2"]));
await s.delete("r1");
out("store", "delete", await s.load("r1"));
out("store", "empty key", await err(() => s.load("  ")));
out("store", "empty value", await err(() => s.save("k", "")));
out("store", "file after", Object.keys(JSON.parse(readFileSync(s.filePath, "utf-8"))));
out("store", "plain value read", await (async () => { const p = join(base, "plain.json"); writeFileSync(p, JSON.stringify({ k: "plain" })); return createSharedZCodeCredentialStore({ filePath: p, env }).load("k"); })());
out("store", "sync load", [loadSharedZCodeCredentialSync("r2", { baseDir: home, env }), loadSharedZCodeCredentialSync("nope", { baseDir: home, env })]);
const corrupt = join(base, "corrupt.json");
writeFileSync(corrupt, "{bad");
const cr = await err(() => createSharedZCodeCredentialStore({ filePath: corrupt, env }).load("k"));
out("store", "corrupt", (cr as { error: string }).error.split(base).join("<BASE>"));
out("store", "corrupt files", readdirSync(base).filter((f) => f.startsWith("corrupt")).sort());
const nonstr = join(base, "nonstr.json");
writeFileSync(nonstr, JSON.stringify({ a: 1 }));
out("store", "non-string", ((await err(() => createSharedZCodeCredentialStore({ filePath: nonstr, env }).load("k"))) as { error: string }).error.split(base).join("<BASE>"));
const arr = join(base, "arr.json");
writeFileSync(arr, "[]");
out("store", "array", ((await err(() => createSharedZCodeCredentialStore({ filePath: arr, env }).load("k"))) as { error: string }).error.split(base).join("<BASE>"));
let fired = 0;
const off = s.onDidChange(() => { fired += 1; });
await s.save("w", "1");
off();
await s.save("w", "2");
out("store", "listener fired", fired);

// callback server
const cb = await createLocalhostOAuthCallbackServer({ callbackPath: "/cb", state: "st" });
out("callback", "url shape", cb.callbackUrl.replace(/:\d+\//, ":PORT/"));
const hit = async (q: string) => { const r = await fetch(cb.callbackUrl.replace("/cb", q)); return [r.status, r.headers.get("content-type"), await r.text()]; };
out("callback", "wrong path", await hit("/other?state=st&code=c"));
out("callback", "wrong state", await hit("/cb?state=zz&code=c"));
out("callback", "ok", await hit("/cb?state=st&code=c1&x=%20y"));
out("callback", "second", await hit("/cb?state=st&code=c2"));
out("callback", "result", await cb.waitForCallback().then((v: unknown) => v, (e: Error) => ({ error: e.message })).then((v: { url?: string }) => v.url ? { ...v, url: v.url.replace(/:\d+\//, ":PORT/") } : v));
await cb.close();
const cb2 = await createLocalhostOAuthCallbackServer({ callbackPath: "/cb", state: "st" });
const r2 = await fetch(`${cb2.callbackUrl}?state=st&error=access_denied&error_description=no`);
out("callback", "denied status", [r2.status, await r2.text()]);
out("callback", "denied", await cb2.waitForCallback().then(() => null, (e: { message: string; code: string; oauthError: string; oauthErrorDescription?: string }) => [e.message, e.code, e.oauthError, e.oauthErrorDescription]));
await cb2.close();
const cb3 = await createLocalhostOAuthCallbackServer({ callbackPath: "/cb", state: "st" });
const r3 = await fetch(`${cb3.callbackUrl}?state=st&authCode=ac&code=cc`);
out("callback", "authCode", [r3.status, (await cb3.waitForCallback()).code]);
await cb3.close();
const cb4 = await createLocalhostOAuthCallbackServer({ callbackPath: "/cb", state: "st" });
const r4 = await fetch(`${cb4.callbackUrl}?state=st`);
out("callback", "missing code", [r4.status, await cb4.waitForCallback().then(() => null, (e: Error) => e.message)]);
await cb4.close();

// browser with a fake spawn
const fake = (mode: "spawn" | "error" | "silent" | "throw") => (exe: string, args: string[], opts: unknown) => {
  if (mode === "throw") throw new Error("spawn threw");
  const child = new EventEmitter() as EventEmitter & { unref(): void };
  child.unref = () => undefined;
  out("browser", `spawn ${mode}`, [exe, args, opts]);
  setTimeout(() => { if (mode === "spawn") child.emit("spawn"); if (mode === "error") child.emit("error", new Error("ENOENT xdg")); }, 5);
  return child;
};
for (const [p, m] of [["linux", "spawn"], ["darwin", "error"], ["win32", "silent"], ["linux", "throw"]] as const) {
  out("browser", `${p} ${m}`, await openUrlInBrowser("http://127.0.0.1:1/x", { platform: p, spawnProcess: fake(m) as never, timeoutMs: 50 }));
}
