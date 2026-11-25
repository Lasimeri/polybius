// Lane s02 observation script: what ZCodium REALLY does for the contracts files of lane s02.
//
// The contracts package validates with zod 3.25.76 (not the zod 4 hoisted at the top of the
// reference tree), so every `from "zod"` of a contracts source file is rewritten to the zod 3
// copy in the reference tree (same Bun onLoad hook as lanes/f05/obs-tools.mjs). The two imports
// of "@zcode/shared" are replaced by their definitions (a counter for localTtftNow, so that the
// timeline of local-turn-preparation is deterministic).
//
// usage: ./x js lanes/s02/probe.mjs <group>
//   group: script ask read bash task-output workflow skill node-repl small prep all

const REF = "/path/to/polybius-dev/ref/ZCodium-build/node_modules";
const SRC = "/path/to/polybius-dev/ZCodium/apps/zcode-cli/packages/contracts/src";
const ZOD3 = `${REF}/@jimp/plugin-blit/node_modules/zod/index.js`;

const SHARED_VIDEO = "const VIDEO_INPUT_MAX_BYTES = 30 * 1024 * 1024;";
const SHARED_TTFT =
  "const LOCAL_TTFT_MAX_PENDING = 128; const localTtftNow = () => globalThis.__ttftNow;";

Bun.plugin({
  name: "zcodium-zod3",
  setup(build) {
    build.onLoad({ filter: /packages\/contracts\/src\/.*\.ts$/ }, async (args) => {
      let text = await Bun.file(args.path).text();
      text = text.replaceAll('from "zod"', `from "${ZOD3}"`);
      text = text.replace(
        /import \{ VIDEO_INPUT_MAX_BYTES \} from "@zcode\/shared";/,
        SHARED_VIDEO,
      );
      text = text.replace(
        /import \{ LOCAL_TTFT_MAX_PENDING, localTtftNow, type LocalTtftDetail \} from "@zcode\/shared";/,
        SHARED_TTFT,
      );
      return { contents: text, loader: "ts" };
    });
  },
});

const group = process.argv[2] ?? "all";
const want = (name) => group === "all" || group === name;

function show(label, schema, input) {
  const result = schema.safeParse(input);
  if (result.success) {
    console.log(`${label}\tok\t${JSON.stringify(result.data)}`);
  } else {
    console.log(`${label}\terr\t${JSON.stringify(result.error.issues)}`);
  }
}

if (want("script")) {
  const m = await import(`${SRC}/workflow/script.ts`);
  console.log("--- script");
  show("meta-minimal", m.WorkflowScriptMetaSchema, { description: "d", name: "n" });
  show("meta-dup", m.WorkflowScriptMetaSchema, {
    description: "d",
    name: "n",
    phases: [{ title: "a" }, { title: "b" }, { title: "a" }, { title: "b" }],
  });
  show("meta-extra", m.WorkflowScriptMetaSchema, { description: "d", name: "n", extra: 1 });
  show("meta-empty-name", m.WorkflowScriptMetaSchema, { description: "d", name: "" });
  show("meta-phase-full", m.WorkflowScriptMetaSchema, {
    description: "d",
    name: "n",
    whenToUse: "w",
    phases: [{ title: "a", detail: "x", model: "m" }],
  });
  show("opts-turns-max", m.WorkflowAgentOptionsSchema, { maxTurns: 200 });
  show("opts-turns-over", m.WorkflowAgentOptionsSchema, { maxTurns: 201 });
  show("opts-timeout-over", m.WorkflowAgentOptionsSchema, { timeoutMs: 86400001 });
  show("opts-isolation", m.WorkflowAgentOptionsSchema, { isolation: "worktree", tools: ["a"] });
  show("opts-bad-isolation", m.WorkflowAgentOptionsSchema, { isolation: "tmp" });
  show("opts-empty-skill", m.WorkflowAgentOptionsSchema, { skills: [""] });
  show("opts-schema", m.WorkflowAgentOptionsSchema, { schema: { a: 1, b: [null] } });
  show("call-ok", m.WorkflowAgentCallInputSchema, { prompt: "p", opts: { label: "l" } });
  show("call-empty", m.WorkflowAgentCallInputSchema, {});
  show("stats-ok", m.ScriptWorkflowRunStatsSchema, {
    agentCalls: 1,
    cachedAgentCalls: 0,
    failedAgentCalls: 0,
    tokens: { cacheRead: 1, cacheWrite: 2, input: 3, output: 4, reasoning: 5, total: 6 },
    toolCalls: 7,
  });
  show("stats-bad", m.ScriptWorkflowRunStatsSchema, {
    agentCalls: -1,
    cachedAgentCalls: 0,
    failedAgentCalls: 0,
    tokens: { cacheRead: 1, cacheWrite: 2, input: 3, output: 4, reasoning: 5, total: 6, x: 1 },
    toolCalls: 1.5,
  });
  console.log(`consts\t${JSON.stringify([m.SCRIPT_WORKFLOW_RUN_STATUSES, m.SCRIPT_WORKFLOW_ACTIVITY_STATUSES, m.SCRIPT_WORKFLOW_DEFINITION_SCOPES])}`);
}

if (want("ask")) {
  const m = await import(`${SRC}/tools/ask-user-question.ts`);
  console.log("--- ask");
  const q = (extra = {}) => ({
    header: "Library",
    question: "Which date library should we use?",
    options: [
      { label: "date-fns", description: "Small functional helpers" },
      { label: "Luxon", description: "Richer timezone model" },
    ],
    ...extra,
  });
  const withPreview = (preview) => ({
    questions: [
      {
        ...q(),
        options: [
          { label: "Compact", description: "Small layout", preview },
          { label: "Detailed", description: "Expanded layout" },
        ],
      },
    ],
  });
  show("valid", m.AskUserQuestionInputSchema, { questions: [q()] });
  show("dup-question", m.AskUserQuestionInputSchema, { questions: [q(), q()] });
  show("dup-label", m.AskUserQuestionInputSchema, {
    questions: [
      q({
        options: [
          { label: "Same", description: "First" },
          { label: "Same", description: "Second" },
        ],
      }),
    ],
  });
  show("other-label", m.AskUserQuestionInputSchema, {
    questions: [
      q({
        options: [
          { label: "Recommended", description: "x" },
          { label: "  OTHER ", description: "y" },
        ],
      }),
    ],
  });
  show("dup-and-other", m.AskUserQuestionInputSchema, {
    questions: [
      q({
        options: [
          { label: "other", description: "First" },
          { label: "other", description: "Second" },
        ],
      }),
    ],
  });
  show("one-option", m.AskUserQuestionInputSchema, {
    questions: [q({ options: [{ label: "a", description: "b" }] })],
  });
  show("multi-select", m.AskUserQuestionInputSchema, { questions: [q({ multiSelect: true })] });
  show("no-questions", m.AskUserQuestionInputSchema, { questions: [] });
  show("annotations", m.AskUserQuestionInputSchema, {
    questions: [q()],
    answers: { a: "b" },
    annotations: { a: { preview: "p", notes: "n" } },
    metadata: { source: "remember" },
  });
  show("bad-annotation", m.AskUserQuestionInputSchema, {
    questions: [q()],
    annotations: { a: { other: 1 } },
  });
  show("answered-missing", m.AskUserQuestionAnsweredInputSchema, { questions: [q()] });
  show("answered-ok", m.AskUserQuestionAnsweredInputSchema, {
    questions: [q()],
    answers: { "Which date library should we use?": "date-fns" },
  });
  show("answered-empty-map", m.AskUserQuestionAnsweredInputSchema, { questions: [q()], answers: {} });
  show("answered-blank", m.AskUserQuestionAnsweredInputSchema, {
    questions: [q()],
    answers: { "Which date library should we use?": "   " },
  });
  show("answered-blank-order", m.AskUserQuestionAnsweredInputSchema, {
    questions: [q()],
    answers: { b: " ", "10": "", a: "ok", "2": "\t" },
  });
  show("answered-dup-and-blank", m.AskUserQuestionAnsweredInputSchema, {
    questions: [q(), q()],
    answers: { x: "" },
  });
  show("preview-markdown", m.AskUserQuestionInputSchema, withPreview("Use `Array<string>` for typed lists."));
  show("preview-fragment", m.AskUserQuestionInputSchema, withPreview("<section><h2>Dense table</h2><p>Shows every file.</p></section>"));
  show("preview-document", m.AskUserQuestionInputSchema, withPreview("<!doctype html><html><body>Full page</body></html>"));
  show("preview-script", m.AskUserQuestionInputSchema, withPreview("<div>Preview</div><script>alert(1)</script>"));
  show("preview-style", m.AskUserQuestionInputSchema, withPreview("<style>.x{color:red}</style><div>Preview</div>"));
  show("preview-comment", m.AskUserQuestionInputSchema, withPreview("<!-- no visible tag -->"));
  show("preview-doctype-only", m.AskUserQuestionInputSchema, withPreview("<!DOCTYPE"));
  show("preview-all", m.AskUserQuestionInputSchema, withPreview("<!doctype html><SCRIPT>x</SCRIPT>"));
  show("preview-body-bare", m.AskUserQuestionInputSchema, withPreview("</body>"));
  show("preview-custom-tag", m.AskUserQuestionInputSchema, withPreview("<my-widget data-x='1'>t</my-widget>"));
  show("preview-lt-text", m.AskUserQuestionInputSchema, withPreview("a < b and c > d"));
  show("preview-empty", m.AskUserQuestionInputSchema, withPreview(""));
  show("output", m.AskUserQuestionOutputSchema, {
    questions: [q()],
    answers: { a: "b" },
  });
  show("output-no-answers", m.AskUserQuestionOutputSchema, { questions: [q()] });
  const json = m.AskUserQuestionInputJsonSchema;
  console.log(`json-required\t${JSON.stringify(json.properties.questions.items.required)}`);
}

if (want("read")) {
  const m = await import(`${SRC}/tools/read.ts`);
  console.log("--- read");
  console.log(`consts\t${JSON.stringify([m.READ_MAX_FILE_SIZE_BYTES, m.READ_MAX_OUTPUT_TOKENS, m.READ_DEFAULT_MAX_LINES, m.READ_IMAGE_MAX_BASE64_BYTES, m.READ_IMAGE_TARGET_BYTES, m.READ_IMAGE_MAX_DIMENSION, m.READ_IMAGE_MAX_INPUT_BYTES, m.READ_IMAGE_TOKEN_TO_BASE64_CHAR_RATIO, m.READ_VIDEO_MAX_INPUT_BYTES])}`);
  show("ok", m.ReadInputSchema, { file_path: "/tmp/a.txt" });
  show("ok-all", m.ReadInputSchema, { file_path: "/tmp/a.txt", offset: 0, limit: 5, pages: "x", extra: 1 });
  show("missing", m.ReadInputSchema, {});
  show("wrong-type", m.ReadInputSchema, { file_path: 3 });
  show("offset-neg", m.ReadInputSchema, { file_path: "/a", offset: -1 });
  show("offset-frac", m.ReadInputSchema, { file_path: "/a", offset: 1.5 });
  show("offset-big", m.ReadInputSchema, { file_path: "/a", offset: 9007199254740992 });
  show("limit-zero", m.ReadInputSchema, { file_path: "/a", limit: 0 });
  show("device", m.ReadInputSchema, { file_path: "/dev/stdin" });
  show("device-upper", m.ReadInputSchema, { file_path: "/DEV/ZERO" });
  show("device-other", m.ReadInputSchema, { file_path: "/dev/null" });
  show("exe", m.ReadInputSchema, { file_path: "/tmp/Setup.EXE" });
  show("so-hidden", m.ReadInputSchema, { file_path: "/tmp/.so" });
  show("so-dir-dot", m.ReadInputSchema, { file_path: "/tmp/lib.d/noext" });
  show("backslash", m.ReadInputSchema, { file_path: "C:\\bin\\app.dll" });
  show("tar-gz", m.ReadInputSchema, { file_path: "/tmp/a.tar.gz" });
  show("dot-only", m.ReadInputSchema, { file_path: "a." });
  show("pdf-pages-ok", m.ReadInputSchema, { file_path: "/tmp/r.pdf", pages: "1-20" });
  show("pdf-pages-wide", m.ReadInputSchema, { file_path: "/tmp/r.pdf", pages: "1-21" });
  show("pdf-pages-open", m.ReadInputSchema, { file_path: "/tmp/r.pdf", pages: "10-" });
  show("pdf-pages-bad", m.ReadInputSchema, { file_path: "/tmp/R.PDF", pages: "nope" });
  show("txt-pages-bad", m.ReadInputSchema, { file_path: "/tmp/n.txt", pages: "nope" });
  show("pdf-pages-and-device", m.ReadInputSchema, { file_path: "/dev/stdin", pages: "1" });
  const text = { type: "text", filePath: "/a", content: "c", numLines: 1, startLine: 1, totalLines: 1 };
  show("out-text", m.ReadOutputSchema, text);
  show("out-text-full", m.ReadOutputSchema, { ...text, sizeBytes: 1, bytesRead: 1, truncated: false, truncatedByTokenCap: true, partialViewNotice: "n" });
  const image = { type: "image", base64: "AA", mimeType: "image/png", originalSize: 10 };
  show("out-image", m.ReadOutputSchema, image);
  show("out-image-full", m.ReadOutputSchema, { ...image, transformedSize: 5, resized: true, compressed: false, compressionStrategy: "s", dimensions: { originalWidth: 1, displayHeight: 2 } });
  show("out-image-bad-mime", m.ReadOutputSchema, { ...image, mimeType: "image/bmp" });
  show("out-video", m.ReadOutputSchema, { type: "video", base64: "AA", mimeType: "video/webm", originalSize: 3 });
  show("out-notebook", m.ReadOutputSchema, { type: "notebook", notebookPath: "/n.ipynb", cells: [{ cellType: "code", source: "s", outputs: [{ type: "stream", text: "t", metadata: { a: 1 } }] }, { cellType: "markdown", source: "m" }] });
  show("out-pdf", m.ReadOutputSchema, { type: "pdf", filePath: "/a.pdf", base64: "AA", originalSize: 1, pages: "1-2" });
  show("out-parts", m.ReadOutputSchema, { type: "parts", filePath: "/a.pdf", numParts: 1, originalSize: 1, pages: [{ ...image, pageNumber: 1 }] });
  show("out-parts-page0", m.ReadOutputSchema, { type: "parts", filePath: "/a.pdf", numParts: 1, originalSize: 1, pages: [{ ...image, pageNumber: 0 }] });
  show("out-unchanged", m.ReadOutputSchema, { type: "file_unchanged", filePath: "/a" });
  show("out-unknown-type", m.ReadOutputSchema, { type: "zip" });
  show("out-no-type", m.ReadOutputSchema, { filePath: "/a" });
  show("out-text-extra", m.ReadOutputSchema, { ...text, extra: 1 });
}

if (want("bash")) {
  const m = await import(`${SRC}/tools/bash.ts`);
  console.log("--- bash");
  show("min", m.BashInputSchema, { command: "ls" });
  show("timeout-str", m.BashInputSchema, { command: "ls", timeout: " 1500 " });
  show("timeout-hex", m.BashInputSchema, { command: "ls", timeout: "0x10" });
  show("timeout-exp", m.BashInputSchema, { command: "ls", timeout: "1e3" });
  show("timeout-empty", m.BashInputSchema, { command: "ls", timeout: "  " });
  show("timeout-word", m.BashInputSchema, { command: "ls", timeout: "abc" });
  show("timeout-inf", m.BashInputSchema, { command: "ls", timeout: "Infinity" });
  show("timeout-neg", m.BashInputSchema, { command: "ls", timeout: -5 });
  show("timeout-frac", m.BashInputSchema, { command: "ls", timeout: 0.5 });
  show("timeout-null", m.BashInputSchema, { command: "ls", timeout: null });
  show("bg-yes", m.BashInputSchema, { command: "ls", run_in_background: " YES " });
  show("bg-one", m.BashInputSchema, { command: "ls", run_in_background: 1 });
  show("bg-zero", m.BashInputSchema, { command: "ls", run_in_background: 0 });
  show("bg-two", m.BashInputSchema, { command: "ls", run_in_background: 2 });
  show("bg-off", m.BashInputSchema, { command: "ls", dangerouslyDisableSandbox: "off" });
  show("bg-maybe", m.BashInputSchema, { command: "ls", dangerouslyDisableSandbox: "maybe" });
  show("bg-null", m.BashInputSchema, { command: "ls", run_in_background: null });
  show("extra", m.BashInputSchema, { command: "ls", cwd: "/" });
  show("no-command", m.BashInputSchema, {});
  show("out-min", m.BashOutputSchema, { stdout: "a", stderr: "", interrupted: false });
  show("out-full", m.BashOutputSchema, {
    stdout: "a", stderr: "b", status: "timed_out", exitCode: 124, signal: "SIGTERM", timedOut: true,
    cancelled: false, stdoutTruncated: true, stderrTruncated: false, stdoutBytes: 1, stderrBytes: 2,
    rawOutputPath: "/r", interrupted: true, isImage: false, backgroundTaskId: "b", backgroundedByUser: true,
    assistantAutoBackgrounded: false, dangerouslyDisableSandbox: true, returnCodeInterpretation: "i",
    noOutputExpected: true, structuredContent: [1, "a", null], persistedOutputPath: "/p",
    stdoutPersistedOutputPath: "/so", stderrPersistedOutputPath: "/se", persistedOutputSize: 9,
    stdoutPersistedOutputSize: 1, stderrPersistedOutputSize: 2, staleReadFileStateHint: "h",
    ghRateLimitHint: "g", perf: { totalMs: 5, permissionWaitMs: 0 },
  });
  show("out-bad", m.BashOutputSchema, { stdout: "a", stderr: "", interrupted: false, exitCode: 1.5, status: "weird", stdoutBytes: -1 });
  console.log(`error-codes\t${JSON.stringify(m.BashErrorCode)}`);
  console.log(`description\t${JSON.stringify(m.BashInputJsonSchema.properties.description.description)}`);
  console.log(`timeout-description\t${JSON.stringify(m.BashInputJsonSchema.properties.timeout.description)}`);
}

if (want("task-output")) {
  const m = await import(`${SRC}/tools/task-output.ts`);
  console.log("--- task-output");
  console.log(`description\t${JSON.stringify(m.TASK_OUTPUT_PROVIDER_DESCRIPTION)}`);
  console.log(`aliases\t${JSON.stringify(m.TASK_OUTPUT_ALIASES)}`);
  show("defaults", m.TaskOutputInputSchema, { task_id: "agent_1" });
  show("block-false", m.TaskOutputInputSchema, { task_id: "agent_1", block: "false", timeout: 0 });
  show("block-true", m.TaskOutputInputSchema, { task_id: "agent_1", block: "true" });
  show("block-upper", m.TaskOutputInputSchema, { task_id: "agent_1", block: "TRUE" });
  show("block-one", m.TaskOutputInputSchema, { task_id: "agent_1", block: "1" });
  show("block-null", m.TaskOutputInputSchema, { task_id: "agent_1", block: null });
  show("block-undefined-key", m.TaskOutputInputSchema, { task_id: "agent_1", block: undefined });
  show("timeout-over", m.TaskOutputInputSchema, { task_id: "agent_1", timeout: 600001 });
  show("timeout-neg", m.TaskOutputInputSchema, { task_id: "agent_1", timeout: -1 });
  show("timeout-frac", m.TaskOutputInputSchema, { task_id: "agent_1", timeout: 1.5 });
  show("timeout-str", m.TaskOutputInputSchema, { task_id: "agent_1", timeout: "5" });
  show("extra", m.TaskOutputInputSchema, { task_id: "agent_1", extra: true });
  show("no-id", m.TaskOutputInputSchema, {});
  show("result-null", m.TaskOutputResultSchema, { retrieval_status: "timeout", task: null });
  show("result-task", m.TaskOutputResultSchema, {
    retrieval_status: "success",
    task: { task_id: "t", task_type: "bash", status: "completed", description: "d", output: "o", exitCode: null, error: "e", prompt: "p", result: "r", outputFile: "f" },
  });
  show("result-exit", m.TaskOutputResultSchema, {
    retrieval_status: "success",
    task: { task_id: "t", task_type: "bash", status: "completed", description: "d", output: "o", exitCode: 3 },
  });
  show("result-missing-task", m.TaskOutputResultSchema, { retrieval_status: "not_ready" });
  show("result-bad", m.TaskOutputResultSchema, { retrieval_status: "waiting", task: { task_id: "t" } });
}

if (want("workflow")) {
  const m = await import(`${SRC}/tools/workflow.ts`);
  console.log("--- workflow");
  console.log(`consts\t${JSON.stringify([m.WORKFLOW_SCRIPT_MAX_LENGTH, String(m.WORKFLOW_RUN_ID_PATTERN)])}`);
  show("empty", m.WorkflowInputSchema, {});
  show("script-empty-string", m.WorkflowInputSchema, { script: "" });
  show("script", m.WorkflowInputSchema, { script: "x" });
  show("name", m.WorkflowInputSchema, { name: "x" });
  show("name-empty", m.WorkflowInputSchema, { name: "" });
  show("script-path", m.WorkflowInputSchema, { scriptPath: "/p" });
  show("resume-ok", m.WorkflowInputSchema, { resumeFromRunId: "wf_abc-123" });
  show("resume-bad", m.WorkflowInputSchema, { resumeFromRunId: "wf_ab" });
  show("resume-upper", m.WorkflowInputSchema, { resumeFromRunId: "wf_ABCDEF" });
  show("args-null", m.WorkflowInputSchema, { name: "x", args: null });
  show("args-array", m.WorkflowInputSchema, { name: "x", args: [1, "a", { b: null }] });
  show("only-ignored", m.WorkflowInputSchema, { title: "t", description: "d" });
  show("extra", m.WorkflowInputSchema, { name: "x", surprise: 1 });
  show("extra-and-empty", m.WorkflowInputSchema, { surprise: 1 });
  const tooLong = m.WorkflowInputSchema.safeParse({ script: "x".repeat(524289) });
  console.log(`script-too-long\t${tooLong.success}\t${JSON.stringify(tooLong.error?.issues)}`);
  const atMax = m.WorkflowInputSchema.safeParse({ script: "x".repeat(524288) });
  console.log(`script-max\t${atMax.success}`);
  show("out-ok", m.WorkflowOutputSchema, { backgroundTaskId: "wf_abcdef", response: "r", runId: "wf_abcdef", status: "backgrounded", traceId: "t" });
  show("out-full", m.WorkflowOutputSchema, { backgroundTaskId: "wf_abcdef", name: "n", response: "r", runId: "wf_abcdef", scriptPath: "/s", status: "failed", traceId: "t" });
  show("out-bad", m.WorkflowOutputSchema, { backgroundTaskId: "x", response: "r", runId: "wf_12345", status: "lost", traceId: "" });
  show("status", m.WorkflowOutputStatusSchema, "completed");
}

if (want("skill")) {
  const m = await import(`${SRC}/tools/skill.ts`);
  console.log("--- skill");
  show("current", m.SkillInputSchema, { skill: "a" });
  show("current-args", m.SkillInputSchema, { skill: "a", args: "x" });
  show("legacy", m.SkillInputSchema, { name: "a" });
  show("legacy-args", m.SkillInputSchema, { name: "a", args: "x" });
  show("both", m.SkillInputSchema, { skill: "a", name: "b", args: "c" });
  show("empty", m.SkillInputSchema, {});
  show("bad-skill-good-name", m.SkillInputSchema, { skill: 1, name: "b" });
  show("empty-name", m.SkillInputSchema, { name: "" });
  show("empty-skill", m.SkillInputSchema, { skill: "" });
  show("bad-args", m.SkillInputSchema, { skill: "a", args: 3 });
  show("bad-args-legacy", m.SkillInputSchema, { name: "a", args: 3 });
  show("not-object", m.SkillInputSchema, "skill");
  show("out-string", m.SkillOutputSchema, "text");
  show("out-structured", m.SkillOutputSchema, { name: "n", content: "c", baseDirectory: "/b", truncated: false });
  show("out-structured-extra", m.SkillOutputSchema, { name: "n", content: "c", baseDirectory: "/b", truncated: false, x: 1 });
  show("out-number", m.SkillOutputSchema, 3);
}

if (want("node-repl")) {
  const m = await import(`${SRC}/tools/node-repl.ts`);
  console.log("--- node-repl");
  show("input-ok", m.JsInputSchema, { code: "1", title: "t" });
  show("input-no-title", m.JsInputSchema, { code: "1" });
  show("input-title-empty", m.JsInputSchema, { code: "1", title: "" });
  show("input-title-long", m.JsInputSchema, { code: "1", title: "x".repeat(121) });
  show("input-title-120", m.JsInputSchema, { code: "1", title: "x".repeat(120) });
  show("input-timeout", m.JsInputSchema, { code: "1", title: "t", timeout_ms: 120000 });
  show("input-timeout-over", m.JsInputSchema, { code: "1", title: "t", timeout_ms: 120001 });
  show("input-timeout-zero", m.JsInputSchema, { code: "1", title: "t", timeout_ms: 0 });
  show("input-timeout-frac", m.JsInputSchema, { code: "1", title: "t", timeout_ms: 1.5 });
  show("input-extra", m.JsInputSchema, { code: "1", title: "t", more: true });
  show("runtime-no-title", m.JsRuntimeInputSchema, { code: "1" });
  show("runtime-title-empty", m.JsRuntimeInputSchema, { code: "1", title: "" });
  show("runtime-order", m.JsRuntimeInputSchema, { title: "t", timeout_ms: 5, code: "1" });
  show("output-min", m.JsOutputSchema, { logs: "" });
  show("output-full", m.JsOutputSchema, {
    result: "r", logs: "l", error: { name: "Error", message: "m", stack: "s", extra: 1 },
    images: [{ base64: "AA", mimeType: "image/png" }], browserScreenshotPaths: ["/a"], responseMeta: { panel: "browser", n: 1 },
  });
  show("output-image-extra", m.JsOutputSchema, { logs: "", images: [{ base64: "AA", mimeType: "image/png", w: 1 }] });
  show("output-error-bad", m.JsOutputSchema, { logs: "", error: { name: "E" } });
}

if (want("small")) {
  console.log("--- small");
  let m = await import(`${SRC}/tools/task-stop.ts`);
  console.log(`task-stop-name\t${m.TASK_STOP_TOOL_NAME}`);
  show("task-stop-empty", m.TaskStopInputSchema, {});
  show("task-stop-both", m.TaskStopInputSchema, { task_id: "t", shell_id: "s" });
  show("task-stop-extra", m.TaskStopInputSchema, { task_id: "t", x: 1 });
  show("task-stop-out", m.TaskStopOutputSchema, { message: "m", task_id: "t", task_type: "bash", command: "c" });
  show("task-stop-out-bad", m.TaskStopOutputSchema, { message: "m" });

  m = await import(`${SRC}/tools/respond-to-coordinator.ts`);
  console.log(`respond-consts\t${JSON.stringify([m.RESPOND_TO_COORDINATOR_TOOL_NAME, m.RESPOND_TO_COORDINATOR_MAX_CONTENT_CHARS])}`);
  show("respond-ok", m.RespondToCoordinatorInputSchema, { summary: "s", message: "m" });
  show("respond-empty", m.RespondToCoordinatorInputSchema, { summary: "", message: "" });
  show("respond-long", m.RespondToCoordinatorInputSchema, { summary: "x".repeat(201), message: "x".repeat(20001) });
  show("respond-emoji-len", m.RespondToCoordinatorInputSchema, { summary: "\u{1F600}".repeat(100), message: "m" });
  show("respond-emoji-over", m.RespondToCoordinatorInputSchema, { summary: "\u{1F600}".repeat(101), message: "m" });
  show("respond-routing", m.RespondToCoordinatorInputSchema, { summary: "s", message: "m", to: "x" });
  show("respond-out", m.RespondToCoordinatorOutputSchema, { status: "success", responseId: "r", message: "m", error: "e" });
  show("respond-out-bad", m.RespondToCoordinatorOutputSchema, { status: "ok", responseId: "r", message: "m", to: "x" });

  m = await import(`${SRC}/tools/list-saved-workflows.ts`);
  console.log(`lsw-name\t${m.LIST_SAVED_WORKFLOWS_TOOL_NAME}`);
  show("lsw-in", m.ListSavedWorkflowsInputSchema, {});
  show("lsw-in-extra", m.ListSavedWorkflowsInputSchema, { cwd: "/" });
  show("lsw-out", m.ListSavedWorkflowsOutputSchema, { workflows: [{ name: "a", description: "d", scope: "project", path: "/p" }] });
  show("lsw-out-invalid", m.ListSavedWorkflowsOutputSchema, { workflows: [], invalid: [{ path: "/p", reason: "r" }] });
  show("lsw-out-bad", m.ListSavedWorkflowsOutputSchema, { workflows: [{ name: "" }], invalid: [{}] });

  m = await import(`${SRC}/tools/send-message.ts`);
  console.log(`send-consts\t${JSON.stringify([m.SEND_MESSAGE_TOOL_NAME, m.SEND_MESSAGE_MAX_CONTENT_CHARS])}`);
  show("send-ok", m.SendMessageInputSchema, { to: "agent_1", summary: "s", message: "m" });
  show("send-long", m.SendMessageInputSchema, { to: "x".repeat(201), summary: "", message: "x".repeat(20001) });
  show("send-extra", m.SendMessageInputSchema, { to: "a", summary: "s", message: "m", priority: 1 });
  show("send-out", m.SendMessageOutputSchema, { status: "success", messageId: "m", agentId: "a", delivery: "resumed_background", error: "e", message: "x", outputFile: "o", taskId: "t" });
  show("send-out-min", m.SendMessageOutputSchema, { status: "failed", messageId: "m" });
  show("send-out-bad", m.SendMessageOutputSchema, { status: "queued", messageId: "m", delivery: "later" });

  m = await import(`${SRC}/tools/resolve-workflow-question.ts`);
  console.log(`rwq-name\t${m.RESOLVE_WORKFLOW_QUESTION_TOOL_NAME}`);
  show("rwq-in", m.ResolveWorkflowQuestionInputSchema, { question_id: "dwfq-1", answer: "yes" });
  show("rwq-in-empty", m.ResolveWorkflowQuestionInputSchema, { question_id: "", answer: "" });
  show("rwq-out", m.ResolveWorkflowQuestionOutputSchema, { ok: true, qid: "q", response: "r" });
  show("rwq-out-false", m.ResolveWorkflowQuestionOutputSchema, { ok: false, qid: "", response: "r" });

  m = await import(`${SRC}/tools/escalate.ts`);
  console.log(`escalate-name\t${m.ESCALATE_TOOL_NAME}`);
  show("escalate-in", m.EscalateInputSchema, { question: "q", context: "c" });
  show("escalate-in-min", m.EscalateInputSchema, { question: "q" });
  show("escalate-in-empty", m.EscalateInputSchema, { question: "" });
  show("escalate-out-answered", m.EscalateOutputSchema, { status: "answered", message: "m", qid: "q" });
  show("escalate-out-refused", m.EscalateOutputSchema, { status: "refused", message: "m", reason: "budget_exhausted" });
  show("escalate-out-bad", m.EscalateOutputSchema, { status: "refused", message: "m", reason: "other" });

  m = await import(`${SRC}/tools/submit-result.ts`);
  console.log(`submit-name\t${m.SUBMIT_RESULT_TOOL_NAME}`);
  show("submit-obj", m.SubmitResultInputSchema, { result: { a: [1, null] } });
  show("submit-null", m.SubmitResultInputSchema, { result: null });
  show("submit-missing", m.SubmitResultInputSchema, {});
  show("submit-extra", m.SubmitResultInputSchema, { result: 1, extra: 1 });
  show("submit-out", m.SubmitResultOutputSchema, { status: "accepted" });
  show("submit-out-bad", m.SubmitResultOutputSchema, { status: "rejected" });
  console.log(`typed\t${JSON.stringify(m.typedSubmitResultInputSchema({ type: "object", description: "mine", properties: { a: { type: "string" } } }))}`);
  console.log(`typed-plain\t${JSON.stringify(m.typedSubmitResultInputSchema({ type: "string" }))}`);
  console.log(`typed-empty\t${JSON.stringify(m.typedSubmitResultInputSchema({}))}`);

  m = await import(`${SRC}/tools/resume-workflow-run.ts`);
  console.log(`resume-name\t${m.RESUME_WORKFLOW_RUN_TOOL_NAME}`);
  show("resume-in", m.ResumeWorkflowRunInputSchema, { run_id: "dwfrun-1" });
  show("resume-in-bad", m.ResumeWorkflowRunInputSchema, { runId: "dwfrun-1" });
  show("resume-out", m.ResumeWorkflowRunOutputSchema, { ok: true, runId: "r", response: "x", status: "backgrounded", backgroundTaskId: "r" });
  show("resume-out-bad", m.ResumeWorkflowRunOutputSchema, { ok: true, runId: "", response: "x", status: "completed", backgroundTaskId: "" });

  m = await import(`${SRC}/tools/list-models.ts`);
  console.log(`list-models-name\t${m.LIST_MODELS_TOOL_NAME}`);
  show("lm-in", m.ListModelsInputSchema, {});
  show("lm-in-extra", m.ListModelsInputSchema, { provider: "zhipu" });
  show("lm-out", m.ListModelsOutputSchema, {
    current: "zhipu/glm-5.3",
    models: [
      { id: "zhipu/glm-5.3", providerId: "zhipu", modelId: "glm-5.3", providerLabel: "Zhipu", reasoningLevels: ["low", "high"], defaultReasoningLevel: "high", contextWindow: 200000 },
      { id: "anthropic/haiku", providerId: "anthropic", modelId: "haiku", reasoningLevels: [], disabledReason: "off" },
    ],
  });
  show("lm-out-frac", m.ListModelsOutputSchema, { models: [{ id: "a", providerId: "b", modelId: "c", reasoningLevels: [], contextWindow: 1000.5 }] });
  show("lm-out-extra", m.ListModelsOutputSchema, { models: [{ id: "a", providerId: "b", modelId: "c", reasoningLevels: [], tier: "lite" }] });
  show("lm-out-missing", m.ListModelsOutputSchema, {});

  m = await import(`${SRC}/tools/eval-workflow-snippet.ts`);
  console.log(`eval-consts\t${JSON.stringify([m.EVAL_WORKFLOW_SNIPPET_TOOL_NAME, m.EVAL_WORKFLOW_SNIPPET_DEFAULT_TIMEOUT_MS, m.EVAL_WORKFLOW_SNIPPET_MAX_TIMEOUT_MS, m.EVAL_WORKFLOW_SNIPPET_MIN_TIMEOUT_MS, m.EVAL_WORKFLOW_SNIPPET_SOURCE_ERROR, m.EVAL_WORKFLOW_SNIPPET_MAX_LOGS, m.EVAL_WORKFLOW_SNIPPET_MAX_LOG_CHARS, m.EVAL_WORKFLOW_SNIPPET_MAX_ARTIFACT_BYTES])}`);
  show("eval-in-empty", m.EvalWorkflowSnippetInputSchema, {});
  show("eval-in-code", m.EvalWorkflowSnippetInputSchema, { code: "x", timeoutMs: 1000 });
  show("eval-in-both", m.EvalWorkflowSnippetInputSchema, { code: "x", path: "/p" });
  show("eval-in-empty-code", m.EvalWorkflowSnippetInputSchema, { code: "" });
  show("eval-in-timeout-low", m.EvalWorkflowSnippetInputSchema, { code: "x", timeoutMs: 999 });
  show("eval-in-timeout-high", m.EvalWorkflowSnippetInputSchema, { code: "x", timeoutMs: 600001 });
  show("eval-in-timeout-frac", m.EvalWorkflowSnippetInputSchema, { code: "x", timeoutMs: 1000.5 });
  show("eval-out", m.EvalWorkflowSnippetOutputSchema, { ok: true, diagnostics: [{ code: 2304, column: 1, line: 2, message: "m" }], logs: ["a"], response: "r", durationMs: 5 });
  show("eval-out-long-log", m.EvalWorkflowSnippetOutputSchema, { ok: false, diagnostics: [], logs: ["x".repeat(2049)], response: "r", durationMs: -1 });
  show("eval-out-log-2048", m.EvalWorkflowSnippetOutputSchema, { ok: false, diagnostics: [], logs: ["x".repeat(2048)], response: "r", durationMs: 0 });

  m = await import(`${SRC}/tools/glob.ts`);
  show("glob-in", m.GlobInputSchema, { pattern: "*.ts" });
  show("glob-in-extra", m.GlobInputSchema, { pattern: "*.ts", path: "/x", more: 1 });
  show("glob-in-bad", m.GlobInputSchema, { path: 1 });
  show("glob-out", m.GlobOutputSchema, { durationMs: 1, numFiles: 0, filenames: [], truncated: false });
  show("glob-out-bad", m.GlobOutputSchema, { durationMs: -1, numFiles: 1.5, filenames: [1], truncated: "no", extra: 1 });
  console.log(`glob-codes\t${JSON.stringify(m.GlobErrorCode)}`);

  m = await import(`${SRC}/tools/apply-patch.ts`);
  show("patch-in", m.ApplyPatchInputSchema, { patch_text: "*** Begin Patch" });
  show("patch-in-extra", m.ApplyPatchInputSchema, { patch_text: "p", x: 1 });
  const hunk = { oldStart: 1, oldLines: 2, newStart: 1, newLines: 3, lines: [" a", "+b"] };
  show("patch-change", m.ApplyPatchFileChangeSchema, { filePath: "/a", type: "move", movePath: "/b", structuredPatch: [hunk], additions: 1, deletions: 0 });
  show("patch-change-bad", m.ApplyPatchFileChangeSchema, { filePath: "/a", type: "rename", structuredPatch: [{ oldStart: 1.5 }], additions: -1, deletions: 0 });
  show("patch-out", m.ApplyPatchOutputSchema, { files: [], structuredPatch: [hunk], summary: "s" });
  console.log(`patch-codes\t${JSON.stringify(m.ApplyPatchErrorCode)}`);
}

if (want("prep")) {
  console.log("--- prep");
  const m = await import(`${SRC}/tracing/local-turn-preparation.ts`);
  const facts = [];
  globalThis.__ttftNow = 100;
  const unsubscribe = m.observeLocalTurnPreparation("q1", (fact) => facts.push(fact));
  const trace = { queryId: "q1", sessionId: "s", turnId: "t" };
  const context = m.beginLocalTurnPreparation(trace, "context");
  globalThis.__ttftNow = 110;
  const hooks = m.beginLocalTurnPreparation(trace, "hooks");
  globalThis.__ttftNow = 120;
  hooks();
  globalThis.__ttftNow = 130;
  context("failed");
  context("completed");
  hooks("cancelled");
  m.beginLocalTurnPreparation({ ...trace, queryId: "other" }, "tools")();
  m.beginLocalTurnPreparation({ queryId: "q1", sessionId: "s" }, "tools")();
  m.beginLocalTurnPreparation({ queryId: "q1", turnId: "t" }, "tools")();
  m.beginLocalTurnPreparation({ sessionId: "s", turnId: "t" }, "tools")();
  const execution = m.beginLocalTurnPreparation(trace, "execution");
  console.log(`facts\t${JSON.stringify(facts)}`);
  const duplicate = m.observeLocalTurnPreparation("q1", () => facts.push("dup"));
  duplicate();
  execution();
  console.log(`after-duplicate\t${JSON.stringify(facts.slice(-2))}`);
  unsubscribe();
  unsubscribe();
  const late = m.beginLocalTurnPreparation(trace, "hooks");
  late();
  console.log(`after-unsubscribe\t${facts.length}`);
  // a throwing publish does not escape and does not stop later facts
  const seen = [];
  const throwing = m.observeLocalTurnPreparation("q2", (fact) => {
    seen.push(fact.id);
    throw new Error("boom");
  });
  const end = m.beginLocalTurnPreparation({ queryId: "q2", sessionId: "s", turnId: "t" }, "mcp");
  end();
  console.log(`throwing\t${JSON.stringify(seen)}`);
  throwing();
  // the capacity limit of 128 pending subscriptions
  const disposers = [];
  for (let i = 0; i < 130; i++) disposers.push(m.observeLocalTurnPreparation(`cap${i}`, () => {}));
  const captured = [];
  m.observeLocalTurnPreparation("cap-last", (fact) => captured.push(fact));
  m.beginLocalTurnPreparation({ queryId: "cap-last", sessionId: "s", turnId: "t" }, "hooks")();
  m.beginLocalTurnPreparation({ queryId: "cap127", sessionId: "s", turnId: "t" }, "hooks")();
  console.log(`capacity\t${captured.length}`);
  // a sequence number is per subscription and survives end
  const run = [];
  const unsub = m.observeLocalTurnPreparation("seq", (fact) => run.push(fact.id));
  for (let i = 0; i < 3; i++) m.beginLocalTurnPreparation({ queryId: "seq", sessionId: "s", turnId: "t" }, "hooks")();
  console.log(`sequence\t${JSON.stringify(run)}`);
  unsub();
}
