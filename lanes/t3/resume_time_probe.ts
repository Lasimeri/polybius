// What the original's `/resume` list prints as a session's time (lane t3, BRIEF-8 part 2c): the
// CLI's `buildSessionSelection` (command-center/selections.ts, `formatTime` of utils.ts) on one
// session updated at 2026-12-01 11:34:56 UTC, run with the process time zone set to a fixed
// fixture zone one hour ahead of UTC (local time 12:34). The TUI's selection panel prints `meta`
// as it is, in parentheses (tui app-selection-panel.tsx `selectionRowDetail`).
// Run: TZ=Europe/Berlin ./x js lanes/t3/resume_time_probe.ts
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { buildSessionSelection } = await import(`${R}/cli/src/command-center/selections.ts`);

const out = (label: string, value: unknown) => console.log(`${label}\t${JSON.stringify(value)}`);
const updatedAt = Date.UTC(2026, 11, 1, 11, 34, 56);
out("tz", Intl.DateTimeFormat().resolvedOptions().timeZone);
out("offsetMinutes", new Date(updatedAt).getTimezoneOffset());
out("localHourMinute", `${new Date(updatedAt).getHours()}:${new Date(updatedAt).getMinutes()}`);
out("updatedAtMs", updatedAt);
for (const [label, value] of [
  ["date", new Date(updatedAt)],
  ["number", updatedAt],
  ["isoString", new Date(updatedAt).toISOString()],
] as const) {
  const selection = buildSessionSelection([
    {
      id: "sess_probe",
      title: "Probe",
      directory: "/w",
      updatedAt: value,
    },
  ] as never);
  out(`meta.${label}`, selection.items[0]?.meta);
}
process.exit(0);
