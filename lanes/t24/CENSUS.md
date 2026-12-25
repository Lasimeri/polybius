# Census of the original's source files that are in no ledger row

Scope: apps/zcode-cli/packages/* and packages/* without ui, desktop, server, client,
zcode-server-cli. Extensions .ts .tsx .js .mjs .cjs, without .d.ts, node_modules, dist,
dist-types, build, coverage, .turbo. Packages found by ls: 30 under apps/zcode-cli/packages and
12 under packages (android, e2e-report, formal-proof, model-option-map, provider, provider-node,
rpc, services, shared, stream-animate, web, zcode-cua). packages/android holds no file of these
extensions (9 .kt files).

## How to get the numbers again (from lanes/t24)

    tcc -Wall -Werror -run tools/census.c ORIGINAL_ROOT ../../ledger/port.tsv tools/pkg.jq .
    awk -v out=. -f tools/tables.awk census.tsv gaps.tsv banned.tsv

Files written: census.tsv (deliverable 1), summary.tsv (a), gaps.tsv (b, with the chain),
banned.tsv (c), undecided.tsv (e), proposed-rows*.tsv, edges.tsv, unresolved.tsv,
control.tsv, ledger-strings.tsv, check.txt.

## Findings first

1. BY NAMED IMPORTS NOTHING IS MISSING. 0 files that are in no row are reached from any ledger
   file by a name it imports (gaps.tsv class named-value, named-type, barrel-file: 0 rows).
2. All 453 closure gaps hang on ONE first step: cli/src/main.ts imports
   packages/services/src/node.ts (in no row) for two names, initializeDataRootNonInteractive and
   resolveDataRootActionFromEnv. node.ts passes them on from data-root (initializer.ts has a row).
   The rest of what node.ts imports and re-exports comes in through the barrel only.
3. CONTROL (check.txt, control.tsv): the closure by name from cli/src/main.ts ALONE reaches
   1,680 of the 1,696 PORT rows of my scope and 0 files that are in no row (1 is passed
   through: node.ts). So the ledger is the closure by name of the entry file PLUS those 16
   rows (table "The 16 rows" below).
4. So what the ledger lacks is NOT found by imports. It is found among programs started by path
   (section d, plugin servers) and among files nobody imports (section e).
5. TRAP: the ledger has a row with id 0 (apps/zcode-cli/packages/cli/src/main.ts). In
   census.tsv in_ledger = 0 means "no row" ONLY when ledger_class is empty.
6. Path convention, for new rows: kebab and camel case to snake_case; x.ts beside a directory x/
   becomes x/x.rs; a leading digit gets the prefix n; main, lib, mod, impl and Rust keywords get
   a trailing underscore. The rule reproduces 1,696 of 1,696 PORT rows of my scope.

## The 16 rows the closure by name from main.ts does not reach

Importers from edges.tsv, tests left out (control.tsv names the 16). "How it got in" for
node-repl-host and zcode-cua is what the brief of this lane says; for the other six the import
facts are all I have, the ledger's history was not read.

| row | imported by (e = export-from, s = import, t = types) | how it got in |
|---|---|---|
| node-repl-host src/server.ts | nothing imports it (4 tests); a program of its own | added: the package was found because another needed it |
| node-repl-host src/browser-bridge, cua-broker, process-lifecycle, result, tool-contract | server.ts (s) | the same |
| node-repl-host src/cua-bridge.ts | server.ts (s), cua-broker.ts (t) | the same |
| node-repl-host src/runtime-bridge.ts | browser-bridge.ts (s), browser-use-plugin src/browser-client.ts (s) | the same |
| zcode-cua index.js | server.ts (s), cua-broker.ts (t) | added 2026-12-24 |
| zcode-cua host-display-contract.js | cua-bridge.ts (s), result.ts (s) | added 2026-12-24 |
| adapters src/auth/bigmodel-oauth.ts | adapters src/auth/index.ts (e) | a barrel line of a file with a row |
| adapters src/provider/index.ts | adapters src/index.ts (e) | the same |
| adapters src/tools/index.ts | adapters src/index.ts (e) | the same |
| core src/runtime-task/index.ts | core src/index.ts (e) | the same |
| shared src/gen-ui/tweakProtocol.ts | shared src/gen-ui/contract.ts (e) | the same |
| shared src/node/officialPluginCache.ts | shared src/node.ts (e) | the same |

So the ledger's makers DID take barrel lines of files that have rows (the last six), and did
not go through services/src/node.ts, which has no row.

## The services that are not ported: the 410 barrel-only files of packages/services, by directory

gaps.tsv, class barrel-only, package packages/services, directory under packages/services/src
(awk over columns 2, 3, 9). Banned-by-path files are not in it (13, listed in banned.tsv).
"types" = reached by type edges only.

| directory | files | lines | types: files | types: lines |
|---|---|---|---|---|
| zcode-agent | 37 | 21997 | 1 | 18 |
| bots | 38 | 15269 | 3 | 236 |
| session | 43 | 13978 | 3 | 79 |
| conversation-share | 11 | 6520 | 0 | 0 |
| model-provider | 27 | 5136 | 0 | 0 |
| git | 15 | 4778 | 0 | 0 |
| (files of src/) | 7 | 3910 | 2 | 543 |
| settings-sync | 2 | 2443 | 0 | 0 |
| oauth | 11 | 2326 | 1 | 39 |
| process | 10 | 2254 | 2 | 160 |
| cua-permission-broker | 11 | 2027 | 0 | 0 |
| subagents | 7 | 2023 | 0 | 0 |
| feedback | 6 | 1903 | 0 | 0 |
| plugin-sync | 4 | 1549 | 0 | 0 |
| skills | 3 | 1400 | 0 | 0 |
| terminal | 5 | 1339 | 1 | 32 |
| file | 5 | 1337 | 0 | 0 |
| system | 4 | 1244 | 0 | 0 |
| orcarouter | 6 | 1218 | 6 | 1218 |
| commands | 3 | 1197 | 0 | 0 |
| runtime-tools | 7 | 1194 | 0 | 0 |
| project-storage | 9 | 1152 | 0 | 0 |
| storage | 12 | 1111 | 2 | 86 |
| providers | 7 | 988 | 0 | 0 |
| usage-stats | 6 | 966 | 1 | 317 |
| skill-sync | 5 | 940 | 0 | 0 |
| mcp-sync | 2 | 873 | 0 | 0 |
| zcode-session | 5 | 867 | 0 | 0 |
| setting | 6 | 782 | 0 | 0 |
| highspeed | 4 | 779 | 0 | 0 |
| plugin-ui-bridge | 8 | 730 | 0 | 0 |
| remote-projects | 5 | 724 | 0 | 0 |
| hooks | 4 | 677 | 0 | 0 |
| project | 4 | 667 | 0 | 0 |
| fs | 2 | 530 | 0 | 0 |
| task-groups | 4 | 528 | 0 | 0 |
| memory | 3 | 506 | 0 | 0 |
| official-mcp | 2 | 494 | 0 | 0 |
| onboarding | 3 | 487 | 0 | 0 |
| cloud-content | 3 | 480 | 0 | 0 |
| plugins | 5 | 439 | 0 | 0 |
| gen-ui | 6 | 363 | 1 | 15 |
| source-server-workspace | 3 | 349 | 0 | 0 |
| broadcast | 2 | 319 | 0 | 0 |
| output-style | 2 | 315 | 0 | 0 |
| credential | 3 | 305 | 0 | 0 |
| task-facts | 3 | 272 | 1 | 65 |
| coding-plan-subscription | 2 | 219 | 0 | 0 |
| marketing-touch | 3 | 214 | 0 | 0 |
| device | 1 | 212 | 0 | 0 |
| bot-project-runtime | 2 | 211 | 1 | 36 |
| fileWatcher | 2 | 172 | 0 | 0 |
| project-workspace-navigation | 2 | 164 | 1 | 35 |
| client-config | 2 | 110 | 0 | 0 |
| media-preview | 1 | 94 | 0 | 0 |
| prompt-attachment-transfer | 2 | 92 | 0 | 0 |
| window-controller | 1 | 84 | 1 | 84 |
| source-server-management | 1 | 75 | 1 | 75 |
| client-scenes | 2 | 74 | 0 | 0 |
| project-catalog | 3 | 73 | 1 | 14 |
| startup-storage | 2 | 53 | 1 | 16 |
| window-project-directory | 2 | 42 | 2 | 42 |
| remote-sync | 1 | 35 | 0 | 0 |
| conversation-telemetry | 1 | 28 | 1 | 28 |

This table holds account code that is banned by content and not by path (oauth, coding plan,
parts of bots, usage-stats, highspeed; see section c): it is not a list of what may be ported.

## (a) Per package (summary.tsv)

Total in the ledger: 1,812 files, 370,630 lines (all rows of the ledger are in my scope). In no
row: 2,573 files, 748,171 lines. Columns of "not in ledger" by kind are FILES.

| package | ledger files | ledger lines | not: files | not: lines | source f/l | test f | fixture f | script f | config f |
|---|---|---|---|---|---|---|---|---|---|
| cli:core | 554 | 106156 | 307 | 140276 | 15/1020 | 291 | 1 | 0 | 0 |
| cli:bootstrap | 264 | 71481 | 254 | 117829 | 9/303 | 245 | 0 | 0 | 0 |
| cli:adapters | 219 | 55109 | 169 | 67332 | 2/53 | 158 | 9 | 0 | 0 |
| cli:contracts | 117 | 23039 | 46 | 7030 | 3/36 | 43 | 0 | 0 | 0 |
| cli:dynamic-workflow | 110 | 22932 | 369 | 21530 | 11/1644 | 356 | 0 | 2 | 0 |
| cli:tui | 91 | 13807 | 30 | 6772 | 0/0 | 29 | 0 | 1 | 0 |
| cli:cli | 81 | 10860 | 56 | 19190 | 4/34 | 35 | 1 | 16 | 0 |
| cli:node-repl-host | 8 | 1388 | 7 | 1413 | 0/0 | 6 | 0 | 1 | 0 |
| cli:dynamic-workflow-runtime | 6 | 1570 | 18 | 3394 | 0/0 | 18 | 0 | 0 | 0 |
| cli:i18n | 6 | 1512 | 1 | 61 | 0/0 | 1 | 0 | 0 | 0 |
| cli:shared-types | 1 | 51 | 0 | 0 | 0/0 | 0 | 0 | 0 | 0 |
| cli:office-runtime | 0 | 0 | 74 | 11149 | 53/9205 | 14 | 0 | 6 | 1 |
| cli:visualize-plugin | 0 | 0 | 7 | 20238 | 7/20238 | 0 | 0 | 0 | 0 |
| cli:android-emulator-plugin | 0 | 0 | 18 | 2610 | 16/2321 | 1 | 0 | 1 | 0 |
| cli:ios-simulator-plugin | 0 | 0 | 13 | 1447 | 11/1332 | 1 | 0 | 1 | 0 |
| cli:debug | 0 | 0 | 16 | 5817 | 10/4722 | 4 | 0 | 1 | 1 |
| cli:plugin-creator-plugin | 0 | 0 | 8 | 920 | 0/0 | 3 | 0 | 5 | 0 |
| cli:browser-use-plugin | 0 | 0 | 5 | 371 | 1/17 | 3 | 0 | 1 | 0 |
| cli:superpowers-plugin | 0 | 0 | 4 | 768 | 2/326 | 0 | 0 | 2 | 0 |
| cli:pdf-plugin | 0 | 0 | 3 | 1409 | 0/0 | 0 | 0 | 3 | 0 |
| cli:zcode-cua-plugin | 0 | 0 | 3 | 1322 | 0/0 | 0 | 0 | 3 | 0 |
| cli:restore-legacy-sessions-plugin | 0 | 0 | 2 | 1075 | 0/0 | 0 | 0 | 2 | 0 |
| cli:swift-bridge | 0 | 0 | 1 | 20 | 1/20 | 0 | 0 | 0 | 0 |
| packages/shared | 294 | 53361 | 162 | 34516 | 13/594 | 148 | 1 | 0 | 0 |
| packages/provider | 24 | 4983 | 25 | 7155 | 0/0 | 24 | 0 | 0 | 1 |
| packages/provider-node | 18 | 2158 | 31 | 6323 | 0/0 | 27 | 3 | 0 | 1 |
| packages/model-option-map | 8 | 867 | 2 | 234 | 0/0 | 2 | 0 | 0 | 0 |
| packages/services | 7 | 1292 | 809 | 247356 | 479/126158 | 326 | 4 | 0 | 0 |
| packages/zcode-cua | 4 | 64 | 10 | 360 | 8/318 | 1 | 0 | 0 | 1 |
| packages/web | 0 | 0 | 64 | 9725 | 32/4167 | 31 | 0 | 0 | 1 |
| packages/rpc | 0 | 0 | 29 | 5523 | 20/4063 | 8 | 0 | 0 | 1 |
| packages/stream-animate | 0 | 0 | 17 | 1833 | 16/1809 | 0 | 0 | 0 | 1 |
| packages/formal-proof | 0 | 0 | 3 | 1835 | 2/1823 | 0 | 0 | 0 | 1 |
| packages/e2e-report | 0 | 0 | 10 | 1338 | 9/1314 | 0 | 0 | 0 | 1 |

Kind is assigned BY RULE from the path (census.c kind_of). Not checked by reading. Known wrong:
"script" for files under a scripts/ directory includes plugin payloads (computer-use-client.mjs,
pdf and restore-legacy scripts), which are not build scripts.

## (b) The gaps (gaps.tsv: package, path, lines, first ledger file, needed name, whole chain)

Closure of static imports, export-from, import type, import(), require(); new URL(...) is not
followed; files banned by path are listed and their imports are not followed.

| class | files | lines |
|---|---|---|
| by a named import, code (named-value) | 0 | 0 |
| by a named import, types only (named-type) | 0 | 0 |
| a pure barrel on a named chain (barrel-file) | 0 | 0 |
| through a barrel only | 436 | 117609 |
| banned by the path | 17 | 9485 |
| sum of the closure | 453 | 127094 |

Of the 436 barrel-only: 402 are reached by value edges (114,470 lines), 34 by type edges only
(3,139 lines). Per package: services 410, rpc 16, zcode-cua 8,
shared 2. No gap is in t25's packages or outside a package.

How a name was followed: through export { } from, export *, export { } of an imported binding,
to the declaring file; a name declared by type or interface, or imported with "type", needs
types only. A class or value used only as a type by the importer is NOT detected (counted as
code). import() and namespace imports take the whole module. 13 names were not found and were
taken as whole-module; none of these led to a file without a row. 213 relative and 268
workspace specifiers are unresolved in the whole repository (unresolved.tsv). In my scope,
without new URL: .json and .css targets; @zcode/telemetry and ~/threads (no such package);
and relative .js targets that do not exist in the tree: tests of removed files (bootstrap,
web), dynamic-workflow's imports of dist/, and compiler/compile.ts -> ./libs.generated.js, a
file the build generates (compile.ts has a row).

proposed-rows.tsv holds the rows for named gaps: header only, there are none.
proposed-rows-barrel-only.tsv holds 436 rows for the barrel-only files, for the coordinator to
choose from (flags empty, crate from the nearest row of the same package, "?" where the package
has no row; no collision with a ledger path, check.txt).

CAUTION for the decision: "barrel only" does not say "not to be ported". The owner's order is
every file; it says that no ported code calls these today. services/node.ts is 3,261 lines of
which parts are its own composition code (25 exported functions or classes and constants).

## (c) Banned (banned.tsv; files in no row only)

Path pattern (census.c banned_init): feishu|lark|weixin|wechat|wecom|zhipu|bigmodel|zai as a
word|chatglm, without case; plus camel case zaiX, xZai. Text pattern: feishu|larksuite|weixin|
wechat|wecom|zhipu|bigmodel|chatglm|z.ai, the words Lark and zai, per matching LINE.

| how | kind | files | lines |
|---|---|---|---|
| by path | source | 25 | 11382 |
| by path | test | 12 | 7065 |
| named in the text only | source | 53 | 27401 |
| named in the text only | test | 297 | 236484 |
| named in the text only | fixture, config | 4 | 407 |

The patterns do NOT find: account code that names none of these (oauth, coding plan under other
words), nor other Chinese provider presets (moonshot, deepseek, dashscope and so on). Those were
not searched.

Sample of the second kind: 14 source files, judged on their hit lines and for some on their
first 20 lines, not on a whole read.
- account code as a whole (7): services model-provider/codingPlanProviderAvailability.ts,
  coding-plan-subscription/codingPlanSubscriptionService.ts, oauth/oauthService.ts,
  oauth/repo/oauthCredentialRepo.ts, oauth/oauthUnauthorizedRequest.ts,
  official-mcp/officialMcpCredentials.ts, highspeed/highspeedCardService.ts
- only mentions or mixed (7): services bots/botsService.ts, bots/bots.ts,
  model-provider/legacyZCodeConfigProviderReader.ts, usage-stats/usageStatsService.ts,
  session/offPeakRuntimeModel.ts, session/offPeakMockGateway.ts, web/src/main.tsx
So a text hit alone does not ban a file.

## (d) What stays JavaScript by the plan

Workflow engine. dynamic-workflow-runtime: all 6 source files have a row (class JS).
dynamic-workflow: 110 of 121 source files have a row; the 11 without are src/testing/ (10
files, a journal contract test kit) and scratch/run.mjs. 116 JS rows = 110 + 6.

Plugins (files and lines of the five extensions; .py .sh .ps1 payloads are not counted: 19 py,
12 sh, 3 ps1 in my scope).

| plugin | files | lines | started or imported by the program | loaded or run by the model's code |
|---|---|---|---|---|
| android-emulator | 18 | 2610 | src/** 16 files 2321: MCP server, manifest "node dist/mcp/server.js" | none of these |
| ios-simulator | 13 | 1447 | src/** 11 files 1332: the same | none |
| documents, spreadsheets, presentations, pdf | pdf 3 | 1409 | their server is dist/server.mjs, built from office-runtime/src/adapters/main.ts | pdf scripts/*.js |
| browser-use | 5 | 371 | none (node-repl-host is the server and has rows) | src/browser-client.ts 17 lines, built to scripts/browser-client.mjs |
| zcode-cua | 3 | 1322 | none | scripts/computer-use-client.mjs 1202 lines |
| visualize | 7 | 20238 | listed by the program as required seed files (assets) | assets/*.js, vendor libraries (19,526 lines) |
| superpowers | 4 | 768 | none | brainstorming/server.cjs (started by a skill shell script) and others |
| plugin-creator | 8 | 920 | none | skills scripts |
| restore-legacy-sessions | 2 | 1075 | none | skills scripts |

PORTING CANDIDATES: proposed-rows-plugin-servers.tsv: 47 files, 6,629 lines (android src 16,
ios src 11, office-runtime src 20). crate and the crate part of rust_path are "?": no crate
exists. office-runtime/ui (29 files with other office-runtime source outside src: 33 files,
6,229 lines) is the browser panel the server hands out: the owner or coordinator decides.
The classes in this table rest on the manifests, the program's plugin definitions
(ledger-strings.tsv) and build scripts; the plugin source files themselves were not read.

## (e) Not decided (undecided.tsv)

Source files in no row, in no ledger file's closure, not banned by path, not in a *-plugin
package: 226 files, 28,292 lines. Of these, 52 files (660 lines) are architecture-governance
scaffolding (module.ts, contract.example.ts). office-runtime (53 files, 9,205 lines) is listed
here by the rule but is judged in (d).

| package | files | lines | what it is |
|---|---|---|---|
| services | 46 | 1467 | the server-side service layer; these are small helpers, scaffolding and a few unimported files (largest: session/fileChangeTracker.ts 241, providers/codexConfigToml.ts 233, session/continuousStreamCoalescer.ts 226) |
| web | 30 | 3839 | the web client, graphical (React, browser), not one of t25's five: needs a decision |
| debug | 10 | 4722 | a developer viewer: Node server plus React app |
| dynamic-workflow | 11 | 1644 | journal contract test kit and a scratch script |
| formal-proof | 2 | 1823 | a developer tool: enumerates the product's behaviour state space (README) |
| stream-animate | 16 | 1809 | a developer web page with its own server (frame charts); read from the file list only |
| e2e-report | 9 | 1314 | viewer for end-to-end test results |
| core | 15 | 1020 | includes apply-patch, patch-apply, patch-parser, workflow and target tool handlers that only tests import (applyPatchToolEntry is commented out in handlers/index.ts), and scaffolding |
| rpc | 4 | 763 | examples/ only |
| bootstrap | 9 | 303 | scaffolding and three unimported or test-only files |
| shared | 11 | 240 | scaffolding and three unimported files |
| adapters, cli, contracts | 9 | 123 | index files, scaffolding, one test script |
| swift-bridge | 1 | 20 | placeholder |

## Outside any package (neither t24's nor t25's scope)

Source files of these extensions that no package of packages/ or apps/zcode-cli/packages/
holds (find, node_modules, dist, .git pruned; counts of files): scripts 131, docs 124, .agents
86, apps/zcode-cli/e2e 29, apps/zcode-cli/tools 22, apps/dev-docs 26, apps/zcode-cli tests 6,
scripts 4 and others 3, harness 3, .vscode 3, root 4. The owner's "every file" covers them;
no lane has them.

## Limits

- Programs started by a path built at run time (path.join of pieces) are not found.
- The lexer is not a TypeScript parser; regex literals and JSX are handled by heuristics.
  Its check is the control of finding 3, not a read of the files.

## The files in no package of either measuring lane (run 3)

Tool tools/outside.c: a walk of the original minus the paths of census.tsv (column 2) and
lanes/t25/gui.tsv (column 2). Tables: outside.tsv (one row per file) and outside-named.tsv.
These two lists hold source files only, so non-source files inside packages are in here too
(column in_package). Left out by directory name: build 24 files, .git 28 files; node_modules,
dist, out, coverage none. NAMED = the file's name (8 characters or more) stands as a whole
name in 1 to 20 of the 1,812 ledger files. Command:
`tcc -Wall -Werror -run tools/outside.c ORIGINAL_ROOT PORT.TSV CENSUS.TSV GUI.TSV outside.tsv outside-named.tsv`

Total 9152 files, 1263534 lines of text, 123121256 bytes; 5399 of them inside a package. NAMED 287, AMBIGUOUS 287, NOT-NAMED 8578.

By top directory, those with 20 files or more (all are in outside.tsv):

| top | files | lines | bytes | named | ambiguous |
|---|---|---|---|---|---|
| docs | 2428 | 441727 | 61728271 | 37 | 91 |
| packages/desktop | 2085 | 97462 | 5625421 | 6 | 70 |
| apps/zcode-cli/packages | 1948 | 91668 | 4010101 | 142 | 16 |
| packages/web | 1152 | 1508 | 954285 | 2 | 70 |
| .agents | 427 | 338757 | 12559544 | 20 | 16 |
| third-party | 212 | 54905 | 2890383 | 1 | 1 |
| apps/zcode-cli/docs | 160 | 41232 | 2237445 | 9 | 6 |
| scripts | 153 | 42781 | 2836841 | 1 | 2 |
| apps/zcode-cli/.agents | 130 | 20071 | 685026 | 11 | 1 |
| packages/ui | 90 | 1734 | 1378019 | 3 | 2 |
| packages/android | 44 | 2206 | 160038 | 4 | 2 |
| (root) | 42 | 80985 | 3220202 | 7 | 3 |
| apps/zcode-cli/e2e | 37 | 5942 | 204188 | 8 | 3 |
| apps/dev-docs | 32 | 7188 | 271379 | 2 | 1 |
| apps/zcode-cli/tools | 27 | 4412 | 144043 | 4 | 1 |
| packages/services | 24 | 2382 | 97209 | 2 | 0 |
| apps/zcode-cli/dependencies | 21 | 97 | 22627559 | 2 | 0 |

By kind (extension), the 14 with 40 files or more, from tools/outside-tables.awk: md 2,773 files
(158 named), svg 2,358, txt 1,779, json 1,089 (90 named), mjs 175, js 115, png 109, ts 95, tsx 89,
html 62, mdx 55, py 45 (2 named), xsd 43, cs 40.

### The 40 largest named files (bytes)

| file | lines | bytes | ledger files | first of them |
|---|---|---|---|---|
| pnpm-lock.yaml | 23887 | 806881 | 1 | apps/zcode-cli/packages/adapters/src/context/index.ts:296 |
| apps/zcode-cli/pnpm-lock.yaml | 6722 | 221202 | 1 | apps/zcode-cli/packages/adapters/src/context/index.ts:296 |
| config/provider/zcode-builtin.json | 6095 | 177930 | 5 | apps/zcode-cli/packages/cli/src/provider-runtime-env.ts:18 |
| docs/v4-refactor/10-protocol-spec.md | 1693 | 129462 | 1 | packages/shared/src/zcode-protocol-v4/toolDisplay.ts:161 |
| .agents/skills/react-best-practices/AGENTS.md | 3723 | 108427 | 8 | packages/shared/src/zcode-slash-command-help.ts:45 |
| apps/zcode-cli/.agents/skills/vercel-react-best-practices/AGENTS.md | 3810 | 108261 | 8 | packages/shared/src/zcode-slash-command-help.ts:45 |
| apps/zcode-cli/packages/bundled-skills/skills/dynamic-workflows/SKILL.md | 1607 | 91699 | 15 | packages/shared/src/zcode-protocol/index.ts:2938 |
| docs/dynamic-workflow/transcript-and-notifications.md | 987 | 82881 | 17 | packages/shared/src/zcode-protocol/index.ts:3387 |
| docs/highspeed/highspeed-card-spec.md | 727 | 74153 | 4 | packages/shared/src/highspeed.ts:11 |
| apps/zcode-cli/packages/pdf-plugin/skills/pdf/SKILL.md | 1004 | 73551 | 15 | packages/shared/src/zcode-protocol/index.ts:2938 |
| apps/zcode-cli/packages/pdf-plugin/skills/pdf/briefs/report.md | 1638 | 71635 | 1 | apps/zcode-cli/packages/adapters/src/workflow/index.ts:118 |
| apps/zcode-cli/docs/design/v2/memory/README.md | 909 | 58138 | 1 | apps/zcode-cli/packages/bootstrap/src/app/bundled-plugins.ts:42 |
| package-lock.json | 2049 | 55063 | 1 | apps/zcode-cli/packages/adapters/src/context/index.ts:302 |
| apps/zcode-cli/docs/design/v2/model/README.md | 865 | 54938 | 1 | apps/zcode-cli/packages/bootstrap/src/app/bundled-plugins.ts:42 |
| packages/web/public/favicon.ico | binary | 54556 | 1 | packages/shared/src/web-remote-control.ts:265 |
| apps/zcode-cli/packages/presentations-plugin/skills/pptx/SKILL.md | 783 | 54472 | 15 | packages/shared/src/zcode-protocol/index.ts:2938 |
| docs/plugin-reference-mention.md | 228 | 53007 | 1 | packages/shared/src/zcode-protocol/index.ts:3040 |
| apps/zcode-cli/packages/bundled-skills/skills/dynamic-workflows/examples.md | 1110 | 47899 | 1 | apps/zcode-cli/packages/bootstrap/src/app/bundled-skills.ts:40 |
| docs/mcp-oauth-two-phase.md | 574 | 38949 | 1 | apps/zcode-cli/packages/adapters/src/mcp/oauth.ts:275 |
| .agents/skills/xlsx/SKILL.md | 521 | 36986 | 15 | packages/shared/src/zcode-protocol/index.ts:2938 |
| apps/zcode-cli/docs/design/v2/tool/04-bash.md | 423 | 35787 | 1 | apps/zcode-cli/packages/contracts/src/commands/index.ts:129 |
| apps/zcode-cli/packages/visualize-plugin/skills/visualize/SKILL.md | 281 | 35734 | 15 | packages/shared/src/zcode-protocol/index.ts:2938 |
| apps/zcode-cli/packages/bundled-skills/skills/dynamic-workflows/patterns.md | 794 | 34448 | 1 | apps/zcode-cli/packages/bootstrap/src/app/bundled-skills.ts:39 |
| apps/zcode-cli/packages/browser-use-plugin/docs/api.json | 884 | 32631 | 3 | apps/zcode-cli/packages/core/src/browser-client/documentation.ts:193 |
| apps/zcode-cli/.agents/skills/vercel-react-view-transitions/AGENTS.md | 955 | 32301 | 8 | packages/shared/src/zcode-slash-command-help.ts:45 |
| apps/zcode-cli/packages/visualize-plugin/skills/visualize/assets/visualize.css | 1330 | 30609 | 1 | apps/zcode-cli/packages/bootstrap/src/app/official-plugin-definitions.ts:119 |
| README.md | 390 | 29395 | 1 | apps/zcode-cli/packages/bootstrap/src/app/bundled-plugins.ts:42 |
| .agents/skills/agent-browser/SKILL.md | 697 | 27148 | 15 | packages/shared/src/zcode-protocol/index.ts:2938 |
| docs/v4-refactor/05-transport-and-backpressure.md | 435 | 25147 | 1 | packages/shared/src/zcode-protocol-v4/wire-fault.ts:3 |
| docs/highspeed/highspeed-access-mode-migration.md | 371 | 23966 | 2 | packages/shared/src/zcode-protocol/index.ts:1196 |
| apps/zcode-cli/packages/zcode-cua-plugin/docs/computer-use.md | 470 | 23219 | 1 | apps/zcode-cli/packages/bootstrap/src/app/official-plugin-definitions.ts:88 |
| apps/zcode-cli/docs/design/v2/skill.md | 491 | 22865 | 1 | apps/zcode-cli/packages/bootstrap/src/app/bundled-skills.ts:57 |
| apps/zcode-cli/packages/superpowers-plugin/skills/writing-skills/SKILL.md | 655 | 22624 | 15 | packages/shared/src/zcode-protocol/index.ts:2938 |
| docs/v4-refactor/04-sync-and-recovery.md | 277 | 21042 | 2 | packages/shared/src/zcode-protocol-v4/toolDisplay.ts:162 |
| .agents/specs/bots-astrbot-bridge.md | 302 | 20518 | 1 | packages/shared/src/bots/bridge.ts:2 |
| apps/zcode-cli/packages/documents-plugin/skills/docx/SKILL.md | 315 | 19925 | 15 | packages/shared/src/zcode-protocol/index.ts:2938 |
| apps/zcode-cli/packages/spreadsheets-plugin/skills/xlsx/SKILL.md | 349 | 18553 | 15 | packages/shared/src/zcode-protocol/index.ts:2938 |
| apps/zcode-cli/packages/browser-use-plugin/skills/control-browser/SKILL.md | 181 | 18514 | 15 | packages/shared/src/zcode-protocol/index.ts:2938 |
| docs/task/task-sqlite-index.md | 252 | 17538 | 1 | packages/shared/src/zcode-session-content-profile.ts:6 |
| apps/zcode-cli/packages/visualize-plugin/skills/visualize/assets/visualize.html | 517 | 17507 | 1 | apps/zcode-cli/packages/bootstrap/src/app/official-plugin-definitions.ts:120 |

### The 12 largest of them: what the program does with the file

One read of the named ledger line each (rows that share a line share the read).

| file | verdict | what the line is |
|---|---|---|
| pnpm-lock.yaml (root and apps/zcode-cli) | only the name | context/index.ts:296 looks for that file in the USER'S project to name its package manager |
| config/provider/zcode-builtin.json | READ AT RUN TIME | cli/src/provider-runtime-env.ts:18 names it as an embedded asset; lines 133 and 134 (grep) resolve it beside the entry or in config/ |
| docs/v4-refactor/10-protocol-spec.md | only mentions | a comment in shared toolDisplay.ts |
| the two react-best-practices AGENTS.md | only the name | the help text of /init speaks of the user's AGENTS.md |
| bundled-skills dynamic-workflows/SKILL.md | READ AT RUN TIME (not by this line) | the line named is a comment; bootstrap/src/app/bundled-skills.ts:36 to 41 lists SKILL.md, patterns.md, examples.md as required assets of the pack |
| docs/dynamic-workflow/transcript-and-notifications.md | only mentions | a comment |
| docs/highspeed/highspeed-card-spec.md | only mentions | a comment |
| pdf-plugin skills/pdf/SKILL.md | read at run time, by directory (not by this line) | the line is a comment on frontmatter; skills are found by walking skill directories for the name SKILL.md (assigned by the name; the walk was not read) |
| pdf-plugin skills/pdf/briefs/report.md | unrelated | adapters/src/workflow/index.ts:118 writes a run's own report.md |
| apps/zcode-cli/docs/design/v2/memory/README.md | unrelated | bundled-plugins.ts:42 is the seed list of a plugin's top-level names |

### What this measure finds and what it cannot

- REAL DATA THE PORT NEEDS: the content of the plugins and of the bundled skill pack: 240 files,
  64461 lines, 2785790 bytes under skills, commands, agents, hooks, docs, templates,
  output-styles, .zcode-plugin and .mcp.json of the *-plugin packages and bundled-skills;
  only 93 are NAMED. The program copies plugin directories (bundled-plugins.ts:39 on) and finds
  skills by walking, so a file name search cannot see the rest. They are files to SHIP, not
  files to port; no ledger column says how the port ships them.
- config/provider/zcode-builtin.json: 43 lines match bigmodel, zhipu or z.ai (grep -c): the
  port cannot ship it as it is.
- A name hit is not a use: 9 of the 12 largest are comments, the user's own files, or an
  unrelated file of the same name. Files of one name share their hits (column same_name).

## office-runtime/ui, for the owner's decision (run 3)

Paths under apps/zcode-cli/packages/office-runtime/.

- WHAT IT IS: the browser panel that shows a docx, pdf, pptx or xlsx file. census.tsv: 34 files
  with source extensions under ui/, 6,412 lines (29 source, 5 test), plus panel.css, panel.html.
- ENTRY: ui/bootstrap.ts (a small loader put inline into panel.html) reads assets.json and the
  bundle as MCP resources and runs it; the application is ui/main.tsx (scripts/build.mjs lines
  156, 182 to 204, by grep).
- WHO SERVES IT: the office MCP server, as the resource ui://NAME/panel.html (src/contract.ts:9,
  src/adapters/server.ts:493 on).
- WHO LOADS IT: the graphical app's plugin side pane (packages/ui/src/plugin-ui, which reads MCP
  resources; files named by grep, not read).
- A TERMINAL PROGRAM: cannot run it (it needs a browser page). The only possible use would be to
  write the panel out and open the system's browser, and then the host side of the App protocol
  (tool calls, resources, view reports) would have to be served too; the original has that only
  in the graphical app (assigned from the grep, not read). What a terminal keeps of the server
  without it: read_document and search_document, and open_document's outline.

## packages/web, for the owner's decision (run 3)

- WHAT IT IS: the web client, the graphical app in a browser. census.tsv: 32 source files, 4,167
  lines (run 1's 30 files / 3,839 lines are those of them in no ledger closure): src/auth 9
  files 1,168 lines, src/web-remote-control 8 files 459, the rest of src and vite 15 files 2,540.
- ENTRY: index.html (title "ZCode") loads src/main.tsx, which renders into #root and connects to
  a server over a WebSocket; it also renders the sign-in callback pages (main.tsx:80 to 97).
  Its dependencies: @zcode/client, @zcode/shared, @zcode/ui, react, react-dom (package.json).
- WHO SERVES IT: packages/server hands out the built files from ZCODE_WEB_STATIC_ROOT
  (packages/server/src/entry-http.ts:19); scripts/zcode-distribution/runner.mjs:187 sets it to
  the distribution's web/ directory; scripts/build-zcode.mjs:154 to 177 builds and copies it.
- A TERMINAL PROGRAM: has no use for the client itself. It matters only if the port is to serve
  browsers (remote control from a phone or another machine); then the port's server would hand
  out this build, which stays TypeScript unless it is ported, against "port everything, don't
  reuse code".
- BANNED PART: src/auth holds the Z.ai sign-in (webZaiOAuthConfig.ts, zaiWebOAuthProvider.ts by
  name); whatever is decided, that part is account code.

## The kind rule, repaired (run 3)

tools/census.c, kind_of: in a *-plugin package a file under scripts/ is "build-script" only if
the package's own package.json runs it (build*, check-sdk.mjs, sync-cache.mjs) and it is not
part of a skill; every other one is now "payload-script". The list of names is written into the
rule. ROWS THAT CHANGED KIND: 13 (diff of census.tsv), all build-script to payload-script: pdf 3,
plugin-creator 5, restore-legacy-sessions 2, superpowers 2, zcode-cua 1. build-script 45 files
9,341 lines is now 32 files 4,710 lines; payload-script 13 files 4,631 lines (by difference).
CHECK: the old and the new tool run on today's ledger into two directories: gaps.tsv,
banned.tsv, undecided.tsv, control.tsv, edges.tsv, unresolved.tsv, ledger-strings.tsv,
proposed-rows*.tsv and check.txt are identical; no number of the findings moved. What moved: the
"script f" column of table (a) above, which this note replaces: pdf-plugin 3 -> 0,
zcode-cua-plugin 3 -> 2 (1,322 -> 120 lines), restore-legacy-sessions 2 -> 0, superpowers 2 -> 0,
plugin-creator 5 -> 0. tools/tables.awk has no payload column, so summary.tsv's columns of those
packages no longer add up to the files not in the ledger. The note "Known wrong" above table (a)
is closed by this. lanes/t25/census_lib.h is a frozen copy and keeps the old rule.
