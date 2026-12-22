// Probe (lane t14, run 5): records what the ORIGINAL dynamic-workflow package answers for the two
// script-walking surfaces the port reaches through its host (ruling R-T14-1), and what the
// original core preview and approval compute from them. Writes nothing.
// Run: ./x js lanes/t14/walker_probe.ts
// Lines: "prelude" TAB SCRIPT_PRELUDE_LENGTH
//        "sites" TAB label TAB JSON(hole splice sites or null when collectSites threw)
//        "splice" TAB label TAB hole TAB JSON(body) TAB JSON(spliceHoleBody result or null)
//        "preview" TAB label TAB hole TAB JSON(spliceHoleBodyPreview or null)
//        "worldrun" TAB label TAB JSON(scan) TAB JSON(prepareApproval gate)
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const dwf = await import(`${R}/dynamic-workflow/src/index.ts`);
const { SCRIPT_PRELUDE_LENGTH } = await import(`${R}/dynamic-workflow/src/compiler/compile.ts`);
const { spliceHoleBodyPreview } = await import(`${R}/core/src/tool/handlers/fill-workflow-hole-splice.ts`);
const { evalWorkflowSnippetToolEntry } = await import(`${R}/core/src/tool/handlers/eval-workflow-snippet.ts`);
console.log(`prelude\t${SCRIPT_PRELUDE_LENGTH}`);

const holeSites = (text: string) => {
  try {
    const table = dwf.collectSites(dwf.createWorkflowProgram(text));
    return table.holes.map((h: any) => {
      const last = h.call.arguments[h.call.arguments.length - 1];
      return {
        id: h.id,
        hasBody: h.body !== undefined,
        lastArgumentEnd: last === undefined ? null : last.getEnd(),
        callStart: h.call.getStart(),
      };
    });
  } catch {
    return null;
  }
};
const scripts: Record<string, string> = {
  plain: 'const d = await hole<string>("decide", "pick one");\nreturn d;\n',
  indented:
    'phase("a");\nif (true) {\n    const v = await hole<number>(\n      "count",\n      `how many`,\n    );\n    return v;\n}\n',
  filled: 'const d = await hole<string>("done", "x", async () => {\n  return "y";\n});\nreturn d;\n',
  wide: 'const s = "\u00e9\u{1F600}";\nconst d = await hole<string>("w", `p ${s}`);\nreturn d;\n',
  broken: "const = ;\n",
};
const bodies = ['return "ok";', 'const a = 1;\r\n\r\nreturn String(a);\n', ""];
for (const [label, text] of Object.entries(scripts)) {
  const sites = holeSites(text);
  console.log(`sites\t${label}\t${JSON.stringify(sites)}`);
  const ids = sites === null ? ["hole#missing"] : [...sites.map((s: any) => s.id), "hole#missing"];
  for (const id of ids) {
    for (const body of bodies) {
      let spliced: unknown = null;
      try {
        spliced = dwf.spliceHoleBody(text, dwf.collectSites(dwf.createWorkflowProgram(text)), id, body) ?? null;
      } catch {
        spliced = "threw";
      }
      console.log(`splice\t${label}\t${id}\t${JSON.stringify(body)}\t${JSON.stringify(spliced)}`);
    }
    console.log(`preview\t${label}\t${id}\t${JSON.stringify(spliceHoleBodyPreview(text, id, bodies[0]) ?? null)}`);
  }
}

const snippets: Record<string, string> = {
  none: 'const t = await files.read("a.txt");\nreturn t;\n',
  literal: 'const a = await world.run("lean", ["--version"]);\nconst b = await world.run(`git`, ["status"]);\nconst c = await world.run("lean", []);\nreturn [a, b, c];\n',
  dynamic: 'const cmd = "ls";\nconst a = await world.run(cmd, []);\nreturn a;\n',
  type_error: 'const x: number = "s";\nreturn x;\n',
};
for (const [label, code] of Object.entries(snippets)) {
  const workflow = dwf.createWorkflowProgram(code, { facadeDts: dwf.SNIPPET_FACADE_DTS });
  const compileDiagnostics = dwf.collectDiagnostics(workflow.program);
  const worldRun =
    compileDiagnostics.length > 0 ? null : dwf.collectWorldRunCommands(workflow, dwf.collectSites(workflow));
  const scan = { compileDiagnosticCount: compileDiagnostics.length, worldRun };
  const gate = evalWorkflowSnippetToolEntry.prepareApproval({ code });
  console.log(`worldrun\t${label}\t${JSON.stringify(code)}\t${JSON.stringify(scan)}\t${JSON.stringify(gate)}`);
}
