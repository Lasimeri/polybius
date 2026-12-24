// Lane t23 run 26: lines 204 to 213 of the ORIGINAL's bootstrap/src/app/create-app.ts, the storage
// roots of createZCodeApp. The source is loaded as it is but for one early return before
// `const zcodeSubagentProfileOutcome`, which hands out the locals; nothing after it runs.
// One JSON object per case:
//   { case, dir?, env?, processEnv?, answer }
//   dir:        `storage.dir` of the user's configuration file; absent: the file has none.
//   env:        `options.env`; absent: the option is absent (the port's is required).
//   processEnv: what stands in the environment of the process besides.
//   answer:     storageRoot, cliStorageRoot, modelIoDir.
// SCRATCH is the root of the probe's files, CWD the working directory of the process, HOME the home,
// DATAROOT the data root in it. ASCII. The probe deletes nothing: raise RUN to record again.
// Run: HOME=$PWD/lanes/t23/scratch/home ./x js lanes/t23/app_storage_probe.ts
import fs from "node:fs";
import { join } from "node:path";
type Json = any;
let cut = 0;
Bun.plugin({
  name: "createZCodeApp up to its storage roots",
  setup(build) {
    build.onLoad({ filter: /core\/dist\/environment\.js$/ }, async ({ path }) => ({
      contents: (await Bun.file(path).text()).replace('import { isSea } from "node:sea";', "const isSea = () => false;"), loader: "js",
    }));
    build.onLoad({ filter: /bootstrap\/src\/app\/create-app\.ts$/ }, async ({ path }) => {
      const mark = "    const zcodeSubagentProfileOutcome = await loadZCodeAgentProfiles({\n";
      const parts = (await Bun.file(path).text()).split(mark);
      cut = parts.length - 1;
      return { contents: parts.join(`    if (globalThis.STORAGE) return { storageRoot, cliStorageRoot, modelIoDir } as any;\n${mark}`), loader: "ts" };
    });
  },
});
const PACKAGES = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { createZCodeApp } = await import(`${PACKAGES}/bootstrap/src/app/create-app.ts`);
if (cut !== 1) throw new Error(`the mark was found ${cut} times`);
(globalThis as Json).STORAGE = true;

const RUN = 1;
const SCRATCH = `/path/to/polybius-dev/target/t23/probe-scratch/app-storage-${RUN}`;
if (fs.existsSync(SCRATCH)) throw new Error(`${SCRATCH} exists: raise RUN`);
const CWD = `${SCRATCH}/cwd`;
const HOME = process.env.HOME!;
fs.mkdirSync(CWD, { recursive: true });
process.chdir(CWD);

type Case = { dir?: string; env?: Record<string, string>; processEnv?: Record<string, string> };
const dir = "SCRATCH/data";
const cases: Record<string, Case> = {
  "nothing-given": { env: {} },
  "absolute": { dir, env: {} },
  "ends-in-cli": { dir: "SCRATCH/cli", env: {} },
  "ends-in-cli-and-a-slash": { dir: "SCRATCH/cli/", env: {} },
  "ends-in-another-case": { dir: "SCRATCH/CLI", env: {} },
  "ends-in-a-longer-name": { dir: "SCRATCH/mycli", env: {} },
  "to-fold": { dir: "SCRATCH/a/../b//./c/", env: {} },
  "folds-to-cli": { dir: "SCRATCH/cli/a/..", env: {} },
  "home": { dir: "~/data", env: {} },
  "home-and-a-slash-more": { dir: "~//data/../cli", env: {} },
  "home-alone": { dir: "~", env: {} },
  "home-of-another": { dir: "~other/data", env: {} },
  "relative": { dir: "data", env: {} },
  "relative-with-a-dot": { dir: "./cli", env: {} },
  "development": { dir, env: { ZCODE_RUNTIME_ENV: "development" } },
  "development-in-another-form": { dir, env: { ZCODE_RUNTIME_ENV: " Development\t" } },
  "production": { dir, env: { ZCODE_RUNTIME_ENV: "production" } },
  "test": { dir, env: { ZCODE_RUNTIME_ENV: "test" } },
  "unknown-name": { dir, env: { ZCODE_RUNTIME_ENV: "dev" } },
  "development-of-the-process-alone": { dir, env: {}, processEnv: { ZCODE_RUNTIME_ENV: "development" } },
  "no-env-and-development-of-the-process": { dir, processEnv: { ZCODE_RUNTIME_ENV: "development" } },
  "directory-of-the-environment": { dir, env: { ZCODE_STORAGE_DIR: "SCRATCH/other" } },
};

const silent: Json = { debug() {}, info() {}, warn() {}, error() {}, child: () => silent };
const LOG: string[] = [];
for (const [name, row] of Object.entries(cases)) {
  const file = join(SCRATCH, `${name}.json`);
  const real = (value: Json) => JSON.parse(JSON.stringify(value).replaceAll("SCRATCH", SCRATCH));
  fs.writeFileSync(file, JSON.stringify(row.dir === undefined ? {} : { storage: { dir: real(row.dir) } }));
  Object.assign(process.env, row.processEnv ?? {});
  const answer = await createZCodeApp({
    ...(row.env === undefined ? {} : { env: real(row.env) }), userConfigPath: file, runtimeConfig: { workingDirectory: CWD },
    loggerFactory: { createLogger: () => silent }, providerRegistry: {},
  });
  for (const key of Object.keys(row.processEnv ?? {})) delete process.env[key];
  const text = JSON.stringify({ case: name, ...row, answer })
    .replaceAll(CWD, "CWD").replaceAll(SCRATCH, "SCRATCH").replaceAll(join(HOME, ".zcodium"), "DATAROOT").replaceAll(HOME, "HOME");
  if (/[^\x20-\x7e]/.test(text) || text.includes("/media/")) throw new Error(`${name}: not maskable`);
  LOG.push(text);
}
fs.writeFileSync(join(import.meta.dir, "app_storage_probe.out"), `${LOG.join("\n")}\n`);
console.log(`${LOG.length} rows`);
