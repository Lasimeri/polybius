// Prints the original TUI's mode switching and /mode command: the next mode of each mode, the
// status texts of a switch, the label, the queries and filtered options of drafts, and the
// selected option. Pinned in crates/zc-tui/src/app_mode.rs and app_mode_command.rs.
// Run: ./x js lanes/t3/mode_probe.ts
const P = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/tui/src";
const modeCommand = await import(`${P}/app-mode-command.ts`);
const appMode = await import(`${P}/app-mode.ts`);
const out = (label: string, value: unknown) => console.log(label + "\t" + JSON.stringify(value ?? null));

out("modes", appMode.TUI_SWITCHABLE_MODES);
// The module's internal functions (nextTuiSwitchableMode, formatModeSwitchStatus, ...), taken
// from the original source: its imports removed, its types stripped, evaluated as they are.
const source = await Bun.file(`${P}/app-mode.ts`).text();
const plain = new Bun.Transpiler({ loader: "ts" })
  .transformSync(source)
  .replace(/^import[^;]*;$/gmu, "")
  .replace(/^export /gmu, "");
const internals = new Function(
  "useCallback",
  `${plain}; return { nextTuiSwitchableMode, formatModeSwitchStatus, formatModeSwitchFailedStatus, formatTuiModeLabel, useTuiModeSwitcher };`,
)((fn: unknown) => fn);
for (const mode of ["plan", "build", "guarded", "yolo", "edit", "auto"]) {
  out(`next ${mode}`, [internals.nextTuiSwitchableMode(mode), internals.formatModeSwitchStatus(internals.nextTuiSwitchableMode(mode))]);
}
out("failed", internals.formatModeSwitchFailedStatus(new Error("busy")));
out("labels", [internals.formatTuiModeLabel("yolo"), internals.formatTuiModeLabel("")]);
let status = "";
internals.useTuiModeSwitcher({ mode: "plan", setMode: () => {}, setModeHandler: undefined, setStatus: (s: string) => (status = s) })();
out("no handler", status);
for (const draft of ["/mode", "/mode ", "/mode gu", "/modeb", "/modex", "/mod", "/model", "hello"]) {
  out(`query ${JSON.stringify(draft)}`, modeCommand.modeCommandQuery(draft));
}
for (const draft of ["/mode", "/mode y", "/mode dangerous", "/mode confirm", "/modeg"]) {
  out(`filter ${JSON.stringify(draft)}`, modeCommand.filterModeOptions(draft));
}
// The /mode command of the CLI's command center, with a session in build mode.
const { handleModeCommand } = await import("/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/cli/src/command-center/handlers/mode.ts");
let current = "build";
const deps = { getMode: () => current, setMode: async (mode: string) => (current = mode) } as any;
for (const args of ["", "Guarded", "edit", "auto", "nope", ""]) {
  out(`command ${JSON.stringify(args)}`, await handleModeCommand(args, deps));
}
out("command without setter", await handleModeCommand("yolo", { getMode: () => "build" } as any));
out("selected", modeCommand.selectedModeOption("/mode", { selectedIndex: 9 }, modeCommand.filterModeOptions("/mode")));
out("selected none", modeCommand.selectedModeOption("/mode", undefined, modeCommand.filterModeOptions("/mode")));
