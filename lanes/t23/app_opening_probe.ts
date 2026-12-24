// Lane t23 run 25: lines 153 to 203 of the ORIGINAL's bootstrap/src/app/create-app.ts, the opening
// of createZCodeApp. The source is loaded as it is but for one early return before
// `let nodeReplBrowserBroker`, which hands out the locals; nothing after it runs.
// One JSON object per case:
//   { case, options, files, processEnv?, adapter?, events, answer }
//   options:    what the case hands in (loggerFactory is always the recorder). SCRATCH stands for
//               the root of the case's files, CWD for the working directory of the process, ABOVE
//               for the directory over CWD, DATAROOT for the data root in the home.
//   processEnv: what stands in the environment of the process besides.
//   events:     in their order: ["clock"] a reading of the clock (it answers 0, 10, 20, ...),
//               ["create", category, N] createLogger, ["child", M, context, N] a child N of logger
//               M, [level, M, message, context].
//   answer:     the locals. logger and modelLogger are numbers of the events; config holds the
//               members of configResult that the options decide; switches are the process's.
//   A generated id is SESSION, TRACE or SPAN; `shapes` then tells their form (x: a digit of base 16).
// ASCII. The probe deletes nothing: raise RUN to record again.
// Run: HOME=$PWD/lanes/t23/scratch/home ./x js lanes/t23/app_opening_probe.ts
import fs from "node:fs";
import { dirname, join } from "node:path";
type Json = any;
let cut = 0;
Bun.plugin({
  name: "the opening of createZCodeApp alone",
  setup(build) {
    build.onLoad({ filter: /core\/dist\/environment\.js$/ }, async ({ path }) => ({
      contents: (await Bun.file(path).text()).replace('import { isSea } from "node:sea";', "const isSea = () => false;"), loader: "js",
    }));
    build.onLoad({ filter: /bootstrap\/src\/app\/create-app\.ts$/ }, async ({ path }) => {
      const mark = "  let nodeReplBrowserBroker: NodeReplBrowserBroker | undefined;\n";
      const parts = (await Bun.file(path).text()).split(mark);
      cut = parts.length - 1;
      const locals = "appVersion, sessionId, traceContext, workingDirectory, configResult, loggerFactory, logger, startupTimer, modelLogger";
      return { contents: parts.join(`  if (globalThis.OPENING) return { ${locals} } as any;\n${mark}`), loader: "ts" };
    });
  },
});
const PACKAGES = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { createZCodeApp } = await import(`${PACKAGES}/bootstrap/src/app/create-app.ts`);
const { getOfficialServiceSwitches } = await import("/path/to/polybius-dev/ref/ZCodium-build/packages/shared/src/index.ts");
if (cut !== 1) throw new Error(`the mark was found ${cut} times`);
(globalThis as Json).OPENING = true;

const RUN = 2;
const SCRATCH = `/path/to/polybius-dev/target/t23/probe-scratch/app-opening-${RUN}`;
if (fs.existsSync(SCRATCH)) throw new Error(`${SCRATCH} exists: raise RUN`);
const CWD = `${SCRATCH}/cwd`;
fs.mkdirSync(CWD, { recursive: true });
process.chdir(CWD);

let events: Json[] = [];
let now = 0;
performance.now = () => {
  events.push(["clock"]);
  return (now += 10) - 10;
};
let loggers = 0;
const logger = (): Json => {
  const number = loggers++;
  const note = (level: string) => (message: string, context: Json) => events.push([level, number, message, context ?? null]);
  return {
    number, debug: note("debug"), info: note("info"), warn: note("warn"), error: note("error"),
    child: (context: Json) => {
      const child = logger();
      events.push(["child", number, context, child.number]);
      return child;
    },
  };
};
const loggerFactory: Json = {
  createLogger: (category: string) => {
    const made = logger();
    events.push(["create", category, made.number]);
    return made;
  },
};

const given = { sessionId: "sess_a", traceContext: { traceId: "trace_a", spanId: "span_a", sessionId: "sess_a" } };
const at = (workingDirectory?: string, more: Json = {}) => ({ ...given, runtimeConfig: { ...(workingDirectory === undefined ? {} : { workingDirectory }), ...more } });
const NO_USER = { userConfigPath: "SCRATCH/none.json" };
const work = { ...at("SCRATCH/work"), ...NO_USER };
const user = { "user.json": { ui: { locale: "zh-CN" } } };
const hook = { hooks: { enabled: true, events: { Stop: [{ hooks: [{ type: "command", command: "true" }] }] } } };
type Case = { options: Json; files?: Json; processEnv?: Record<string, string>; adapter?: boolean };
const cases: Record<string, Case> = {
  "nothing-given": { options: { ...NO_USER } },
  "session-given": { options: { ...NO_USER, sessionId: "sess_b" } },
  "session-empty": { options: { ...NO_USER, sessionId: "" } },
  "trace-given": { options: { ...NO_USER, traceContext: { traceId: "trace_a" } } },
  "trace-of-another-session": { options: { ...work, traceContext: { traceId: "trace_b", sessionId: "sess_other" } } },
  "trace-with-everything": { options: { ...work, traceContext: {
    traceId: "trace_a", queryId: "query_a", spanId: "span_a", parentSpanId: "span_0", sessionId: "sess_a", turnId: "turn_a",
    attributes: { module: "mine", startupKind: "mine", traceId: "trace_mine", count: 3 } } } },
  "version-given": { options: { ...work, version: "1.2.3" } },
  "version-empty": { options: { ...work, version: "" } },
  "resume-true": { options: { ...work, resume: true } },
  "resume-false": { options: { ...work, resume: false } },
  "adapter-given": { options: { ...work }, adapter: true },
  "directory-to-fold": { options: { ...at("SCRATCH/work/../other//here/."), ...NO_USER } },
  "directory-slash-at-the-end": { options: { ...at("SCRATCH/work/"), ...NO_USER } },
  "directory-relative": { options: { ...at("one/../two/"), ...NO_USER } },
  "directory-above": { options: { ...at("../beside"), ...NO_USER } },
  "directory-empty": { options: { ...at(""), ...NO_USER } },
  "directory-missing": { options: { ...at(), ...NO_USER } },
  "user-file": { options: { ...work, userConfigPath: "SCRATCH/user.json" }, files: user },
  "user-file-skipped": { options: { ...work, userConfigPath: "SCRATCH/user.json", skipUserConfig: true }, files: user },
  "user-file-not-skipped": { options: { ...work, userConfigPath: "SCRATCH/user.json", skipUserConfig: false }, files: user },
  "project-file": { options: { ...work, projectConfigPath: "SCRATCH/project.json" }, files: { "project.json": { ui: { locale: "en-US" }, ...hook } } },
  "project-file-with-identity": {
    options: { ...at("SCRATCH/work", { memory: { workspaceIdentity: "ssh:one" } }), ...NO_USER, projectConfigPath: "SCRATCH/project.json" },
    files: { "project.json": hook },
  },
  "command-line-over-files": {
    options: { ...at("SCRATCH/work", { mode: "plan", toolAllowlist: ["Read"], toolDisallowlist: [] }), userConfigPath: "SCRATCH/user.json", uiLocale: "en-US" },
    files: user,
  },
  "locale-detected": { options: { ...work, uiLocale: "auto", uiDetectedLocale: "zh-CN" } },
  "locale-of-the-environment": { options: { ...work, uiLocale: "auto", env: { LANG: "zh_CN.UTF-8" } } },
  "switches-of-the-process": { options: { ...work }, processEnv: { ZCODIUM_ENABLE_OFFICIAL_MARKETPLACE: "1", ZCODIUM_ENABLE_OFFICIAL_CLIENT_CONFIG: "0" } },
  "switches-gone-again": { options: { ...work } },
  "switches-of-the-options": { options: { ...work, env: { ZCODIUM_ENABLE_OFFICIAL_MARKETPLACE: "1" } } },
};

const LOG: string[] = [];
for (const [name, { options, files = {}, processEnv, adapter }] of Object.entries(cases)) {
  const place = join(SCRATCH, name);
  for (const [file, content] of Object.entries(files)) {
    fs.mkdirSync(dirname(join(place, file)), { recursive: true });
    fs.writeFileSync(join(place, file), JSON.stringify(content));
  }
  [events, now, loggers] = [[], 0, 0];
  Object.assign(process.env, processEnv ?? {});
  const handed = JSON.parse(JSON.stringify({ env: {}, ...options }).replaceAll("SCRATCH", place));
  const made = await createZCodeApp({ ...handed, loggerFactory, providerRegistry: {}, ...(adapter ? { modelAdapter: {} } : {}) });
  for (const key of Object.keys(processEnv ?? {})) delete process.env[key];
  const { configResult, sessionId, traceContext } = made;
  const { config, sources } = configResult;
  const shapes: Record<string, string> = {};
  let text = JSON.stringify({
    case: name, options: { env: {}, ...options }, files, ...(processEnv ? { processEnv } : {}), ...(adapter ? { adapter } : {}), events,
    answer: {
      appVersion: made.appVersion, sessionId, traceContext, workingDirectory: made.workingDirectory,
      sameFactory: made.loggerFactory === loggerFactory, logger: made.logger.number, modelLogger: made.modelLogger.number,
      config: {
        locale: config.ui.locale, permission: config.permission, env: sources.env,
        user: [sources.user.path ?? null, sources.user.loaded], project: [sources.project.path ?? null, sources.project.loaded],
        identity: sources.project.workspaceHookSnapshot?.workspaceIdentity ?? null,
      },
      switches: getOfficialServiceSwitches(),
    },
  });
  const generated: [string, string, Json][] = [
    ["SESSION", sessionId, options.sessionId],
    ["TRACE", traceContext.traceId, options.traceContext],
    ["SPAN", traceContext.spanId, options.traceContext],
  ];
  for (const [word, id, was] of generated)
    if (was === undefined) {
      shapes[word] = id.replace(/(?<=[_-]|^)[0-9a-f]+(?=-|$)/g, (run) => "x".repeat(run.length));
      text = text.replaceAll(id, word);
    }
  if (Object.keys(shapes).length > 0) text = `${text.slice(0, -1)},"shapes":${JSON.stringify(shapes)}}`;
  // The data root of the home: the port's has another name.
  text = text.replaceAll(join(process.env.HOME!, ".zcodium"), "DATAROOT");
  text = text.replaceAll(place, "SCRATCH").replaceAll(CWD, "CWD").replaceAll(SCRATCH, "ABOVE");
  LOG.push(text.replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`));
}
fs.writeFileSync(join(import.meta.dir, "app_opening_probe.out"), `${LOG.join("\n")}\n`);
console.log(`${LOG.length} rows`);
