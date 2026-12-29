// Which member names do two places of the app object's literal share (create-app.ts 932 to 1289)?
// Each of the five facades that the literal spreads is made by its own factory of the compiled
// original over a hollow input that answers itself to every question, and `Object.keys` names its
// members. The members that the literal writes itself are read from the compiled text.
//
// Run: HOME=<Rust-Port>/lanes/t23/scratch/home /usr/bin/node lanes/t23/app_spreads_probe.mjs
// Rows: { place, members } in the order of the literal, then { shared: { name: [places] } }.
// No facade's member is called. No network, no child, no store. ASCII. The probe deletes nothing.
import fs from "node:fs";
import { fileURLToPath } from "node:url";

const DIST = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/bootstrap/dist/app";
const SCRATCH = "/path/to/polybius-dev/target/t23/probe-scratch/app-spreads";
const OUT = fileURLToPath(new URL("./app_spreads_probe.out", import.meta.url));
if (process.versions.bun) throw new Error("this probe asks node");
if (!process.env.HOME.endsWith("/lanes/t23/scratch/home")) throw new Error("HOME is not the scratch home");
if (fs.existsSync(OUT)) throw new Error("the record exists");

const hollow = new Proxy(function hollow() {}, {
  get(_target, name) {
    if (name === Symbol.iterator) return () => [][Symbol.iterator]();
    if (name === Symbol.toPrimitive) return () => "";
    if (name === "then") return undefined;
    // A factory may join a path as it is called; nothing is written below it.
    if (/(?:Root|Directory)$/.test(String(name))) return `${SCRATCH}/${String(name)}`;
    return hollow;
  },
  apply: () => hollow,
});

await import("./node_ts_hooks.mjs");
const FACTORIES = {
  sessionFacade: ["session-facade.js", "createSessionFacade"],
  workflowFacade: ["workflow-facade.js", "createWorkflowFacade"],
  scriptWorkflowFacade: ["script-workflow-methods.js", "createScriptWorkflowBridge"],
  "createPluginFacadeForApp(": ["plugin-facade.js", "createPluginFacadeForApp"],
  inputFacade: ["input-facade.js", "createInputFacade"],
};

const source = fs.readFileSync(`${DIST}/create-app.js`, "utf8");
const parts = source.split("\n        return {\n            sessionId,");
if (parts.length !== 2) throw new Error(`the literal stands ${parts.length - 1} times`);
const literal = `            sessionId,${parts[1].split("\n        };\n")[0]}`;

const rows = [];
const made = new Set();
let own = [];
const flush = () => {
  if (own.length > 0) rows.push({ place: `own ${rows.length}`, members: own });
  own = [];
};
for (const line of literal.split("\n")) {
  const spread = /^ {12}\.\.\.(.*)$/.exec(line);
  if (spread) {
    const name = Object.keys(FACTORIES).find((key) => spread[1].startsWith(key));
    if (!name) {
      // A spread behind a condition: its names stand deeper in the text.
      own.push("(conditional spread)");
      continue;
    }
    flush();
    const [file, factory] = FACTORIES[name];
    const module = await import(`${DIST}/${file}`);
    rows.push({ place: name.replace("(", ""), members: Object.keys(module[factory](hollow)) });
    made.add(name);
    continue;
  }
  // A member of the literal, or one of a conditional spread.
  const member = /^ {12}(?: {8})?(?:async )?([a-z][A-Za-z]*)(?:: |,$|\()/.exec(line);
  if (member && !["return", "await", "if", "const", "throw"].includes(member[1])) own.push(member[1]);
}
flush();
if (made.size !== 5) throw new Error(`${made.size} of 5 facades were made`);

const places = {};
for (const { place, members } of rows) {
  for (const name of members) (places[name] ??= []).push(place);
}
const shared = Object.fromEntries(
  Object.entries(places).filter(([name, at]) => at.length > 1 && name !== "(conditional spread)"),
);
rows.push({ shared });
fs.writeFileSync(OUT, `${rows.map((row) => JSON.stringify(row)).join("\n")}\n`);
const counts = rows.slice(0, -1).map((row) => `${row.place} ${row.members.length}`).join(", ");
console.log(`${counts}; shared: ${JSON.stringify(shared)}`);
