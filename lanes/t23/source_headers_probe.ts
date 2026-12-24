// Lane t23 run 8: the ORIGINAL's buildCliZCodeSourceHeaders (bootstrap/src/model-config.ts). One
// JSON object per line: { name, headers: [[name, value]...] } in the order of the original.
// Facts of this machine are masked by their shape: LOCALE, TIMEZONE, PLATFORM-ARCH, OSCATEGORY,
// OSVERSION. No network, no files but the record.
// Run: ./x js lanes/t23/source_headers_probe.ts  (writes lanes/t23/source_headers_probe.out)
import { writeFileSync } from "node:fs";
import { arch, release } from "node:os";
const SRC = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/bootstrap/src";
const { buildCliZCodeSourceHeaders } = await import(`${SRC}/model-config.ts`);
const intl = Intl.DateTimeFormat().resolvedOptions();
const machine: Record<string, [string, string]> = {
  "X-Client-Language": [intl.locale, "LOCALE"],
  "X-Client-Timezone": [intl.timeZone, "TIMEZONE"],
  "X-Platform": [`${process.platform}-${arch()}`, "PLATFORM-ARCH"],
  "X-Os-Version": [release(), "OSVERSION"],
};
const lines: string[] = [];
function record(name: string, env: Record<string, string>, options: object, extraArg?: string): void {
  if (extraArg) process.argv.push(extraArg);
  const headers = Object.entries(buildCliZCodeSourceHeaders(env, options) as Record<string, string>).map(([key, value]) => {
    const fact = machine[key];
    if (fact) return [key, value === fact[0] ? fact[1] : `UNEXPECTED ${value.length}`];
    return [key, key === "X-Os-Category" ? "OSCATEGORY" : value];
  });
  if (extraArg) process.argv.pop();
  lines.push(JSON.stringify({ name, headers }));
}
record("no version", {}, {});
record("version of the options", {}, { appVersion: "1.2.3" });
record("version of the environment", { ZCODE_APP_VERSION: "9.9.9" }, { appVersion: "1.2.3" });
record("source title", {}, { sourceTitle: "electron" });
record("app server", {}, {}, "app-server");
record("test environment", { ZCODE_ENV: "test" }, {});
writeFileSync(new URL("./source_headers_probe.out", import.meta.url), lines.join("\n") + "\n");
console.log(`source_headers_probe: ${lines.length} cases written`);
