// R24: does the original's `/resume` list show forks? Runs the original's TUI chain
// (listSessionsForTui -> listZCodeSessions -> SqliteSessionStore.listSessions, then
// buildSessionSelection) on an in-memory store holding a root, a fork of it (task type `fork`,
// parentID = the root, as session-fork.ts:169 writes it), a subagent child and a root in another
// directory. Prints the selection rows with the ids replaced by their labels.
// Run: HOME=$PWD/lanes/t2/scratch/resume-home ./x js lanes/t2/resume_list_probe.ts
const ROOT = "/path/to/polybius-dev/Rust-Port/lanes/t2/scratch";
if (process.env.HOME !== `${ROOT}/resume-home`) {
  console.log(`REFUSED: HOME must be ${ROOT}/resume-home`);
  process.exit(2);
}
const B = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { createSqliteSessionStore } = await import(`${B}/adapters/src/storage/session-store/sqlite-session-store.ts`);
const { listZCodeSessions } = await import(`${B}/bootstrap/src/sessions.ts`);
const { listSessionsForTui } = await import(`${B}/cli/src/tui-command-data.ts`);
const { buildSessionSelection } = await import(`${B}/cli/src/command-center/selections.ts`);
const { createSessionId } = await import(`${B}/contracts/src/interfaces/shared.ts`);

const store = await createSqliteSessionStore({ dbPath: ":memory:" });
const DIR = `${ROOT}/resume-work`;
const labels = new Map<string, string>();
let clock = 1_000_000;
async function make(label: string, extra: Record<string, unknown>, directory = DIR) {
  const id = createSessionId();
  labels.set(id, label);
  clock += 1000;
  await store.createSession({
    id,
    projectID: "global",
    slug: label,
    directory,
    title: `title ${label}`,
    version: "probe",
    time: { created: clock, updated: clock },
    ...extra,
  } as never);
  return id;
}
const root = await make("root", {});
await make("fork", { parentID: root, taskType: "fork", title: "Fork of title root" });
await make("child", { parentID: root, taskType: "subagent_child" });
await make("elsewhere", {}, `${ROOT}/resume-other`);
const later = await make("root2", {});

const mask = (text: string) => {
  let out = text;
  for (const [id, label] of labels) out = out.replaceAll(id, `<${label}>`).replaceAll(id.slice(0, 8), `<${label}:8>`);
  return out;
};
const tui = await listSessionsForTui({
  cwd: () => DIR,
  env: {},
  listSessions: (options: Record<string, unknown>) => listZCodeSessions({ ...options, sessionStore: store }),
} as never);
console.log(`tui.count\t${tui.length}`);
for (const row of tui) console.log(`tui.row\t${mask(JSON.stringify(row))}`);
const selection = buildSessionSelection(tui);
for (const item of selection.items) console.log(`selection.item\t${mask(JSON.stringify({ primary: item.primary, meta: item.meta.replace(/^[^|]*\|/, "TIME |"), command: item.command }))}`);
const all = await store.listSessions({ directory: DIR, limit: 50 });
console.log(`store.all.count\t${all.length}\t${mask(all.map((s: { id: string }) => s.id).join(" "))}`);
console.log(`later=${labels.get(later)}`);
