// What the original answers for the Bash tool's result path: return-code reading, provider-error
// status, hint stripping, cwd policy, the persisted-output envelope, the tool output object and
// the text the model reads. Run: ./x js lanes/coord/bash_core_probe.ts
const H = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/src/tool";
const { formatBashModelContent } = await import(`${H}/handlers/bash-model-content.ts`);
const sem = await import(`${H}/handlers/bash-semantics.ts`);
const cwd = await import(`${H}/handlers/bash-cwd-policy.ts`);
const env = await import(`${H}/result-persistence-format.ts`);
const { isBashAutoBackgroundEligible } = await import(`${H}/handlers/bash-background-policy.ts`);
const meta = await import(`${H}/handlers/bash-metadata.ts`);
const { toBashOutput } = await import(`${H}/handlers/bash-output.ts`);

const show = (label: string, value: unknown) => console.log(`${label}\t${JSON.stringify(value)}`);
const stream = (text: string, extra: object = {}) => ({ text, bytes: Buffer.byteLength(text), truncated: false, ...extra });
const result = (over: object = {}) => ({
  status: "completed", exitCode: 0, stdout: stream("hello\n"), stderr: stream(""), durationMs: 12.4,
  timedOut: false, cancelled: false, startedAt: new Date(0), completedAt: new Date(12), pid: 7, ...over,
});

console.log("# interpretBashReturnCode(command, result)");
const codes: [string, object][] = [
  ["ls", { status: "completed", exitCode: 0 }],
  ["false", { status: "failed", exitCode: 1 }],
  ["make", { status: "failed", exitCode: 2 }],
  ["sleep 9", { status: "timed_out" }],
  ["sleep 9", { status: "cancelled" }],
  ["nope", { status: "spawn_error" }],
  ["yes", { status: "failed", exitCode: 1, error: { type: "output_limit", message: "x" } }],
  ["kill -9 $$", { status: "failed", signal: "SIGKILL" }],
  ["grep x f", { status: "failed", exitCode: 1 }],
  ["rg x", { status: "failed", exitCode: 1 }],
  ["grep x f", { status: "failed", exitCode: 2 }],
  ["find / -name x", { status: "failed", exitCode: 1 }],
  ["diff a b", { status: "failed", exitCode: 1 }],
  ["test -f x", { status: "failed", exitCode: 1 }],
  ["[ -f x ]", { status: "failed", exitCode: 1 }],
  ["git diff --quiet", { status: "failed", exitCode: 1 }],
  ["git -C /r grep x", { status: "failed", exitCode: 1 }],
  ["rg x; exit 1", { status: "failed", exitCode: 1 }],
  ["cat f | grep x", { status: "failed", exitCode: 1 }],
];
for (const [command, r] of codes) show(`code ${command} ${JSON.stringify(r)}`, sem.interpretBashReturnCode(command, r) ?? null);

console.log("# isBashProviderErrorStatus(output)");
for (const o of [
  { status: "failed", exitCode: 2 }, { status: "failed", exitCode: 0 }, { status: "failed" }, { status: "completed", exitCode: 2 },
  { status: "failed", exitCode: 1, returnCodeInterpretation: "No matches found" }, { status: "failed", exitCode: 1, returnCodeInterpretation: "Command exited with code 1" },
  { status: "failed", exitCode: 1, returnCodeInterpretation: "Files differ" }, { status: "failed", exitCode: "1" }, { status: "timed_out", exitCode: 1 },
]) show(`provider-error ${JSON.stringify(o)}`, sem.isBashProviderErrorStatus(o));

console.log("# stripClaudeCodeHintLines(stdout)");
for (const s of [
  "plain\n", "a\n<claude-code-hint v=\"1\" />\nb\n", "a\n\n  <claude-code-hint type=\"x\" value=\"y\"/>  \n\n\nb", "<claude-code-hint x />", "<claude-code-hint/>\nkeep",
  "a <claude-code-hint x /> b\n", "a\n\n\n\nb with <claude-code-hint", "x\n\t<claude-code-hint  k=1   />\t\ny\n\n\n\nz",
]) show(`strip ${JSON.stringify(s)}`, sem.stripClaudeCodeHintLines(s));

console.log("# isSilentBashCommand(command) (needs the shell parser)");
for (const c of ["mkdir a", "mkdir a && cd a", "mkdir a || true", "ls", "cp a b; echo done", "", "rm -rf $X", "touch a | cat"]) show(`silent ${JSON.stringify(c)}`, sem.isSilentBashCommand(c));

console.log("# appendBashCwdStderrSuffix(stderr, suffix)");
for (const [s, x] of [["", undefined], ["err\n", undefined], ["", "S"], ["err\r\n\n", "S"], ["err", "S"], ["\n\n", "S"], ["a\nb\n", ""]] as [string, string | undefined][])
  show(`suffix ${JSON.stringify([s, x ?? null])}`, cwd.appendBashCwdStderrSuffix(s, x));

console.log("# decideBashCwdPolicy(input)");
for (const i of [
  { status: "completed", exitCode: 0, resolvedCwd: "/w/sub", workspaceRoot: "/w" },
  { status: "completed", exitCode: 0, resolvedCwd: "/w", workspaceRoot: "/w" },
  { status: "completed", exitCode: 0, resolvedCwd: "/w/../x", workspaceRoot: "/w" },
  { status: "completed", exitCode: 0, resolvedCwd: "/other", workspaceRoot: "/w/" },
  { status: "completed", exitCode: 0, resolvedCwd: "/wx", workspaceRoot: "/w" },
  { status: "completed", exitCode: 1, resolvedCwd: "/other", workspaceRoot: "/w" },
  { status: "failed", exitCode: 0, resolvedCwd: "/other", workspaceRoot: "/w" },
  { status: "completed", exitCode: 0, resolvedCwd: undefined, workspaceRoot: "/w" },
  { status: "completed", exitCode: 0, resolvedCwd: "/other", workspaceRoot: "/w", runtimeScope: "subagent" },
  { status: "completed", exitCode: 0, resolvedCwd: "/w/a//b/", workspaceRoot: "/w" },
]) show(`cwd ${JSON.stringify(i)}`, cwd.decideBashCwdPolicy({ ...i, platform: "linux" } as never));

console.log("# formatPersistedOutputEnvelope / formatGenericPersistedOutputContent");
const long = Array.from({ length: 400 }, (_, i) => `line ${i}`).join("\n");
show("generic short", env.formatGenericPersistedOutputContent({ content: "abc", originalBytes: 999, persistedPath: "/p/o.txt" }));
show("generic 1500", env.formatGenericPersistedOutputContent({ content: "abc", originalBytes: 1500, persistedPath: "/p/o.txt" }));
show("generic 2.5M", env.formatGenericPersistedOutputContent({ content: "abc", originalBytes: 2_500_000, persistedPath: "/p/o.txt" }));
show("generic 3G", env.formatGenericPersistedOutputContent({ content: "abc", originalBytes: 3_000_000_000, persistedPath: "/p/o.txt" }));
const g = env.formatGenericPersistedOutputContent({ content: long, originalBytes: 40_000, persistedPath: "/p/o.txt" });
show("generic long: length, head 90, tail 60", [g.length, g.slice(0, 90), g.slice(-60)]);
const noNl = env.formatGenericPersistedOutputContent({ content: "x".repeat(3000), originalBytes: 3000, persistedPath: "/p" });
show("generic no newline: length, tail 40", [noNl.length, noNl.slice(-40)]);
const earlyNl = env.formatGenericPersistedOutputContent({ content: "ab\n" + "y".repeat(3000), originalBytes: 3003, persistedPath: "/p" });
show("generic early newline: length", earlyNl.length);
show("isPersisted", [env.isPersistedOutputContent(g), env.isPersistedOutputContent("x" + g), env.isPersistedOutputContent("<persisted-output>")]);

console.log("# isBashAutoBackgroundEligible(input)");
for (const i of [{ command: "ls" }, { command: "sleep 5" }, { command: "  sleep 5" }, { command: "sleeper" }, { command: "" }, { command: "  " }, { command: "ls", run_in_background: true }, { command: "ls", run_in_background: false }, { command: "sleep\t5" }])
  show(`auto-bg ${JSON.stringify(i)}`, isBashAutoBackgroundEligible(i as never));

console.log("# bash-metadata");
for (const i of [{ command: "ls -la" }, { command: "ls", description: "List files" }, { command: "ls", description: "" }, {}, null, "x", { command: 5 }, { command: "sed -i s/a/b/ f" }])
  show(`meta ${JSON.stringify(i)}`, [meta.getBashDescription(i), meta.getBashUserFacingName(i), meta.getBashToolUseSummary(i), meta.getBashActivityDescription(i), meta.getBashAutoClassifierInput(i) ?? null]);

console.log("# toBashOutput(result, input, context) -> output, perf");
const ctx = { abortSignal: new AbortController().signal, sessionId: "s", traceId: "t", toolCallId: "c" };
const outs: [string, object, object, object?][] = [
  ["plain", result(), { command: "echo hello" }],
  ["failed 2", result({ status: "failed", exitCode: 2, stdout: stream("out\n"), stderr: stream("boom\n") }), { command: "make" }],
  ["timed out", result({ status: "timed_out", exitCode: undefined, timedOut: true, signal: "SIGTERM", stdout: stream("part"), error: { type: "timeout", message: "Command timed out after 5ms" } }), { command: "sleep 9", timeout: 5 }],
  ["cancelled", result({ status: "cancelled", exitCode: undefined, cancelled: true, stdout: stream("") }), { command: "sleep 9" }],
  ["spawn error", result({ status: "spawn_error", exitCode: undefined, stdout: stream(""), error: { type: "spawn_error", message: "spawn bash ENOENT" } }), { command: "x" }],
  ["persisted", result({ stdout: stream("x".repeat(40), { truncated: true, artifactPath: "/a/out.txt", artifactBytes: 50000, bytes: 90000 }) }), { command: "big" }],
  ["cwd suffix", result({ stderr: stream("warn\n") }), { command: "cd /", dangerouslyDisableSandbox: true }, { stderrSuffix: "Shell cwd was reset to /w", progressTiming: { firstOutputMs: 3 } }],
  ["hint lines", result({ stdout: stream("a\n<claude-code-hint v=\"1\" />\nb\n") }), { command: "tool" }],
];
for (const [label, r, input, options] of outs) {
  const o = await toBashOutput(r as never, input as never, ctx as never, options as never);
  show(`out ${label}`, o);
  show(`perf ${label}`, (o as { perf?: unknown }).perf ?? null);
  show(`model ${label}`, formatBashModelContent(o));
}

console.log("# formatBashModelContent(output)");
const models: [string, unknown][] = [
  ["not an output", { x: 1 }], ["string", "raw"], ["undefined", undefined],
  ["leading blank lines", { stdout: "\n  \n\nreal\nline  \n\n", stderr: "", interrupted: false }],
  ["stderr only", { stdout: "", stderr: "  warn \n", interrupted: false }],
  ["both", { stdout: "out", stderr: "err", interrupted: false }],
  ["interrupted", { stdout: "out", stderr: "", interrupted: true }],
  ["interrupted with stderr", { stdout: "", stderr: "e", interrupted: true }],
  ["failed", { stdout: "o", stderr: "e", interrupted: false, status: "failed", exitCode: 3 }],
  ["failed semantic", { stdout: "", stderr: "", interrupted: false, status: "failed", exitCode: 1, returnCodeInterpretation: "No matches found" }],
  ["background", { stdout: "", stderr: "", interrupted: false, status: "backgrounded", backgroundTaskId: "bg1", rawOutputPath: "/o/bg1.out" }],
  ["background no path", { stdout: "", stderr: "", interrupted: false, status: "backgrounded", backgroundTaskId: "bg1" }],
  ["background by user", { stdout: "", stderr: "", interrupted: false, backgroundTaskId: "bg1", backgroundedByUser: true, persistedOutputPath: "/o/x." }],
  ["assistant auto", { stdout: "", stderr: "", interrupted: false, backgroundTaskId: "bg1", assistantAutoBackgrounded: true }],
  ["hints", { stdout: "o", stderr: "", interrupted: false, staleReadFileStateHint: " stale ", ghRateLimitHint: " gh " }],
  ["persisted small", { stdout: "abc", stderr: "", interrupted: false, persistedOutputPath: "/p/o", persistedOutputSize: 512 }],
  ["persisted kb", { stdout: "abc", stderr: "", interrupted: false, rawOutputPath: "/p/o", stdoutPersistedOutputSize: 1536, stderrPersistedOutputSize: 512 }],
  ["persisted mb no sizes", { stdout: "abc", stderr: "e", interrupted: false, persistedOutputPath: "/p/o", stdoutBytes: 5 * 1024 * 1024, stderrBytes: 0 }],
  ["persisted gb", { stdout: "abc", stderr: "", interrupted: false, persistedOutputPath: "/p/o", persistedOutputSize: 3 * 1024 * 1024 * 1024 }],
  ["persisted zero", { stdout: "", stderr: "", interrupted: false, persistedOutputPath: "/p/o", persistedOutputSize: 0 }],
  ["persisted byte fallback", { stdout: "h" + String.fromCodePoint(0xe9), stderr: "", interrupted: false, persistedOutputPath: "/p/o" }],
  ["structured", { stdout: "o", stderr: "", interrupted: false, structuredContent: [{ type: "text", text: "T" }] }],
  ["empty structured", { stdout: "o", stderr: "", interrupted: false, structuredContent: [] }],
  ["image flag without data url", { stdout: "not an image", stderr: "", interrupted: false, isImage: true }],
  ["empty", { stdout: "", stderr: "", interrupted: false }],
];
for (const [label, o] of models) show(`model ${label}`, formatBashModelContent(o) ?? null);
