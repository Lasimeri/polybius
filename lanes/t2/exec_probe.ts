// What the original answers for the pure parts of the Bash foreground path that lane t2 ports:
// tool-perf, the progress preview, timeout formatting, path segments, source lines, the cwd
// capture wrapper, the shell init snapshot script, shell selection, command construction, the
// child environment and output decoding. Run: ./x js lanes/t2/exec_probe.ts
const P = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const perf = await import(`${P}/core/src/tool/handlers/tool-perf.ts`);
const preview = await import(`${P}/adapters/src/exec/bash-output-preview.ts`);
const utils = await import(`${P}/adapters/src/exec/execution-utils.ts`);
const startup = await import(`${P}/adapters/src/exec/bash-startup-script.ts`);
const cwd = await import(`${P}/adapters/src/exec/cwd-capture.ts`);
const snap = await import(`${P}/adapters/src/exec/shell-init-snapshot.ts`);
const provider = await import(`${P}/adapters/src/exec/bash-shell-provider.ts`);
const cmd = await import(`${P}/adapters/src/exec/execution-command.ts`);
const enc = await import(`${P}/adapters/src/exec/outputEncoding.ts`);

const show = (label: string, value: unknown) => console.log(`${label}\t${JSON.stringify(value)}`);

console.log("# roundNonNegativeMs");
for (const v of [12.4, 12.5, -3, NaN, Infinity, 0.5, 1.5, 2.5, -0.4]) show(`round ${v}`, perf.roundNonNegativeMs(v));

console.log("# commandHash");
const astral = String.fromCodePoint(0x1f600);
const longCmd = "a".repeat(4095) + astral + "b".repeat(5000) + "\u00e9";
for (const c of ["", "echo hello", "make", "sleep 9", "x", "big", "cd /", "tool", "ls -la", "h" + "\u00e9" + astral, longCmd, "z".repeat(4096), "z".repeat(4097)])
  show(`hash ${c.length > 40 ? `len${c.length}` : JSON.stringify(c)}`, perf.commandHash(c));

console.log("# classifyCommand");
for (const c of ["", "   ", "npm test", "  pnpm run test", "bun vitest", "yarn jest x", "npm install x", "bun add y", "git status", "cd a && git log",
  "rg foo", "grep -r x .", "find . -name x", "fd x", "npm run build", "pnpm compile", "curl http://x", "wget y", "gh api /user", "gh pr list",
  "NPM TEST", "echo legit", "a".repeat(2047) + " git", "a".repeat(2048) + " git", "ls\u00a0git", "bundle exec rg", "npm\ttest"])
  show(`classify ${c.length > 40 ? `len${c.length}` : JSON.stringify(c)}`, perf.classifyCommand(c));

console.log("# classifySafeCommandIdentity (parser-free rows)");
for (const c of ["", "   ", "x".repeat(8193)]) show(`identity ${c.length > 40 ? `len${c.length}` : JSON.stringify(c)}`, perf.classifySafeCommandIdentity(c));

console.log("# compact / merge");
show("compact empty", perf.compactToolExecutionTelemetry({}) ?? null);
show("compact some", perf.compactToolExecutionTelemetry({ totalMs: 3, detail: { kind: "command", command: { status: "completed" } } }) ?? null);
show("merge", perf.mergeToolExecutionTelemetry({ totalMs: 1 }, undefined, { permissionWaitMs: 2, totalMs: 5 }) ?? null);

console.log("# buildBashOutputPreview(text, bytesRead, totalBytes, previousLines)");
const lines = (n: number, nl = true) => Array.from({ length: n }, (_, i) => `l${i}`).join("\n") + (nl ? "\n" : "");
const previews: [string, string, number, number, number][] = [
  ["empty", "", 0, 0, 0], ["empty prev", "", 0, 50, 7], ["one", "abc", 3, 3, 0], ["one nl", "abc\n", 4, 4, 0],
  ["three", "a\nb\nc", 5, 5, 0], ["six", lines(6), 18, 18, 0], ["six no nl", lines(6, false), 17, 17, 0],
  ["120", lines(120), 600, 600, 0], ["est", lines(10), 40, 4000, 3], ["est low", lines(10), 40, 41, 900],
  ["lead nl", "\n\nx", 3, 3, 0], ["only nl", "\n", 1, 1, 0], ["astral", "a" + astral + "\nb", 7, 7, 0],
];
for (const [label, t, r, total, prev] of previews) show(`preview ${label}`, preview.buildBashOutputPreview(t, r, total, prev));

console.log("# formatTimeoutDuration");
for (const v of [0, 5, 999.4, 999.6, 1000, 1500, 1050, 59999, 60000, 90000, 3599999, 3600000, 5400000, 7200000, NaN, -5, Infinity]) show(`timeout ${v}`, utils.formatTimeoutDuration(v));

console.log("# sanitizePathSegment (execution-utils)");
for (const v of ["sess_abc-1.2", "a/b c", "", "\u00e9t\u00e9", "x".repeat(130), "call_01:x", astral]) show(`segment ${JSON.stringify(v).slice(0, 40)}`, utils.sanitizePathSegment(v));

console.log("# applyBashSourceScripts");
show("sources none", startup.applyBashSourceScripts("ls", []));
show("sources two", startup.applyBashSourceScripts("ls -la", [
  { path: "/r/shell-snapshots/snapshot-zsh-1-abc.sh", shellPath: "/r/shell-snapshots/snapshot-zsh-1-abc.sh", optional: true },
  { path: "/r/it's.sh", shellPath: "/r/it's.sh" },
  { path: "C:\\r\\a.sh", shellPath: "/c/r/a.sh" },
  { path: "C:\\r\\b c.sh", shellPath: "/c/r/b c.sh", optional: true },
]));

console.log("# createCwdCapturePlan (the random file name replaced by <ID>)");
const plan = cwd.createCwdCapturePlan({ command: { mode: "shell", command: "cd sub && ls", shellProfile: "posix-bash" }, captureCwdAfterSuccess: true } as never, { dialect: "posix", platform: "linux" });
const id = plan.cwdFilePath!.replace(/^.*zcode-/, "").replace(/-cwd$/, "");
show("cwd plan command", (plan.command as { command: string }).command.replaceAll(plan.cwdFilePath!, "<PATH>"));
show("cwd plan file name", plan.cwdFilePath!.replace(id, "<ID>").replace(/^.*\//, ""));
show("cwd plan off", cwd.createCwdCapturePlan({ command: { mode: "shell", command: "ls" } } as never, { dialect: "posix", platform: "linux" }));
show("cwd normalize posix", cwd.normalizeCapturedCwdForHost("/c/x", "posix"));

console.log("# shell init snapshot");
for (const p of ["/bin/zsh", "/usr/bin/bash", "/bin/sh", "/opt/ZSH5", "/bin/dash"]) show(`kind ${p}`, snap.detectShellKind(p));
show("config zsh", snap.detectShellInitConfigPath({ env: { HOME: "/h" }, shellPath: "/bin/zsh" }));
show("config bash", snap.detectShellInitConfigPath({ env: { USERPROFILE: "/u" }, shellPath: "/bin/bash" }));
show("config sh none", snap.detectShellInitConfigPath({ env: {}, shellPath: "/bin/sh" }));
for (const kind of ["zsh", "bash", "sh"] as const)
  for (const exists of [true, false])
    show(`script ${kind} ${exists}`, snap.buildShellInitSnapshotCreationScript({ configExists: exists, configPath: "/h/.rc \"$x`", pathValue: "/a:/b c:it's", shellKind: kind, snapshotPath: "/r/shell-snapshots/s.sh" }));
show("supports", [snap.supportsShellInitSnapshot("posix"), snap.supportsShellInitSnapshot("git-bash"), snap.supportsShellInitSnapshot("cmd"), snap.supportsShellInitSnapshot("legacy-shell"), snap.supportsShellInitSnapshot(undefined)]);

console.log("# resolveEffectiveBashShellSelection (posix, exists injected)");
const has = (set: string[]) => (p: string) => set.includes(p);
const selections: [string, object, string[], object?][] = [
  ["fish shell, zsh in PATH", { SHELL: "/usr/bin/fish", PATH: "/usr/local/bin:/usr/bin" }, ["/usr/bin/zsh", "/usr/bin/bash"]],
  ["bash shell", { SHELL: "/bin/bash", PATH: "/usr/bin" }, ["/bin/bash", "/usr/bin/zsh"]],
  ["bash shell missing", { SHELL: "/opt/bash", PATH: "/usr/bin" }, ["/usr/bin/zsh", "/usr/bin/bash"]],
  ["zsh shell", { SHELL: "/bin/zsh", PATH: "" }, ["/bin/zsh"]],
  ["none", { PATH: "/x" }, []],
  ["fixed only", { SHELL: "/bin/sh" }, ["/opt/homebrew/bin/bash"]],
  ["empty PATH entries", { PATH: "::/q:" }, ["/q/bash"]],
  ["snapshot override", { PATH: "/usr/bin" }, [], { dialect: "posix", path: "/snap/zsh", source: "auto-detected", display: { name: "zsh" } }],
  ["override no path", { PATH: "/usr/bin" }, ["/usr/bin/zsh"], { dialect: "posix", source: "legacy-fallback", display: { name: "system shell" } }],
  ["user-config override", { PATH: "/usr/bin" }, ["/usr/bin/zsh"], { dialect: "posix", path: "/x/bash", source: "user-config", display: { name: "bash" } }],
  ["legacy override", { PATH: "/usr/bin" }, ["/usr/bin/zsh"], { dialect: "legacy-shell", path: "/x/sh", source: "auto-detected", display: { name: "system shell" } }],
];
for (const [label, env, exists, override] of selections)
  show(`select ${label}`, provider.resolveEffectiveBashShellSelection({ env, exists: has(exists), platform: "linux", override } as never));

console.log("# resolveExecutionCommand / setResolvedShellLoginMode / applyResolvedShellCommand");
const env = { SHELL: "/bin/zsh", PATH: "/usr/bin" };
const r1 = cmd.resolveExecutionCommand({ mode: "shell", command: "echo hi", shellProfile: "posix-bash" }, { env, exists: has(["/bin/zsh"]), platform: "linux" });
show("resolve posix-bash", r1);
show("resolve no shell found", cmd.resolveExecutionCommand({ mode: "shell", command: "echo hi", shellProfile: "posix-bash" }, { env: { PATH: "/q" }, exists: has([]), platform: "linux" }));
show("resolve plain shell", cmd.resolveExecutionCommand({ mode: "shell", command: "echo hi" }, { env, platform: "linux" }));
show("resolve shell path", cmd.resolveExecutionCommand({ mode: "shell", command: "echo hi", shell: "/bin/dash" }, { env, platform: "linux" }));
show("resolve argv", cmd.resolveExecutionCommand({ mode: "argv", file: "git", args: ["status"] }, { env, platform: "linux" }));
show("resolve argv no args", cmd.resolveExecutionCommand({ mode: "argv", file: "true" }, { env, platform: "linux" }));
show("login off", cmd.setResolvedShellLoginMode(r1, false));
show("login on", cmd.setResolvedShellLoginMode(cmd.setResolvedShellLoginMode(r1, false), true));
show("login plain", cmd.setResolvedShellLoginMode({ args: [], cwdDialect: "posix", file: "x", shell: true }, false));
show("apply login", cmd.applyResolvedShellCommand(r1, "pwd"));
show("apply nologin", cmd.applyResolvedShellCommand(cmd.setResolvedShellLoginMode(r1, false), "pwd"));
show("apply plain", cmd.applyResolvedShellCommand({ args: ["-x"], cwdDialect: "posix", file: "x", shell: true }, "pwd"));
show("resolve with resolvedShell", cmd.resolveExecutionCommand({ mode: "shell", command: "pwd -P" }, { env, platform: "linux", resolvedShell: cmd.setResolvedShellLoginMode(r1, false) }));

console.log("# buildExecutionEnv (sorted keys)");
const sorted = (e: Record<string, unknown>) => Object.fromEntries(Object.entries(e).sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0)));
const source = { PATH: "/usr/bin", HOME: "/h", LANG: "C", NODE_ENV: "production", FOO: "1", LC_ALL: "POSIX", http_proxy: "http://p:1" };
show("env inherit", sorted(cmd.buildExecutionEnv({ set: { ZCODE_SESSION_ID: "s", FOO: "2" }, unset: ["HOME"] }, { platform: "linux", processEnv: source })));
show("env empty base", sorted(cmd.buildExecutionEnv({ base: "empty", set: { A: "b" } }, { platform: "linux", processEnv: source })));
show("env utf8 inherited", sorted(cmd.buildExecutionEnv(undefined, { platform: "linux", processEnv: { LANG: "de_DE.UTF-8", LC_CTYPE: "" } })));
show("env darwin", sorted(cmd.buildExecutionEnv(undefined, { platform: "darwin", processEnv: {} })));

console.log("# decodeExecutionOutputBuffer");
for (const bytes of [[], [104, 105], [0xc3, 0xa9], [0xff, 0x41], [0xe2, 0x82], [0xed, 0xa0, 0x80], [0xf0, 0x9f, 0x98, 0x80, 0x0a], [0xc0, 0xaf]])
  show(`decode ${JSON.stringify(bytes)}`, enc.decodeExecutionOutputBuffer(Buffer.from(bytes), null));
show("legacy linux", enc.resolveLegacyExecutionOutputEncoding({ platform: "linux", processEnv: {} }));
