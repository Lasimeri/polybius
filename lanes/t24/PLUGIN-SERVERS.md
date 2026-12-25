# The three plugin server sets that have no ledger row

All three were measured, by greps and a few slices; the server source was not read through.
Paths below are under apps/zcode-cli/packages/ of the original. Not done: the pattern of
crates/zc-node-repl-host/src/lib.rs was not read (wind-down).

## Summary

| set | files | lines | tools | external programs | runs on Linux | what the port would need |
|---|---|---|---|---|---|---|
| android-emulator-plugin | 16 | 2,321 | 23 | adb, emulator, avdmanager, java, gradle or gradlew, which | partly | a Rust MCP server process (stdio) |
| ios-simulator-plugin | 11 | 1,332 | 20 | xcrun simctl, xcodebuild, xcode-select, open, idb | no | a Rust MCP server process (stdio) |
| office-runtime (server) | 20 | 2,976 | 15 (5 for the model, 10 app only; open_document is both) | none found | yes | a Rust MCP server process with four document parsers and resources for the panel |

Files and lines: awk over proposed-rows-plugin-servers.tsv (columns 5 and 12). 47 files, 6,629.
"Process as crates/zc-node-repl-host" is the brief's pattern; that it fits is not checked here.

## How the program starts them

The reader and starter: adapters/src/plugins/mcp.ts:23 to 30 merges <plugin root>/.mcp.json with
the manifest's mcpServers (the manifest wins: `{ ...fromFile, ...fromManifest }`), and
resolvePluginMcpServers (line 32) turns them into stdio server configurations for the MCP client.

- android (.zcode-plugin/plugin.json, line 9 on): "android-emulator": "command": "node",
  "args": ["${ZCODE_PLUGIN_ROOT}/dist/mcp/server.js"], "cwd": "${ZCODE_PROJECT_DIR}", env
  ANDROID_PLUGIN_DATA, _SDK_PATH, _DEFAULT_AVD, _API_LEVEL, _BUILD_TOOLS_VERSION,
  _SYSTEM_IMAGE_VARIANT, _SYSTEM_IMAGE_ABI, _JDK_MAJOR (from user_config). .mcp.json says the same
  with CLAUDE_ names.
- ios (.zcode-plugin/plugin.json, line 9 on): "ios-simulator": the same command and args shape;
  env IOS_SIM_PACKAGE_ROOT, IOS_SIM_PLUGIN_DATA, IOS_SIM_DEFAULT_DEVICE, IOS_SIM_UI_BACKEND.
- office (documents-plugin/.zcode-plugin/plugin.json, line 15 on): "documents": "type": "stdio",
  "command": "node", "args": ["${ZCODE_PLUGIN_ROOT}/dist/server.mjs"], "cwd":
  "${ZCODE_PROJECT_DIR}", env ZCODE_WORKSPACE_ROOT. The documents package builds it with
  office-runtime/scripts/build.mjs, which replaces src/profile.ts by the plugin's own name and
  formats. The manifests of the pdf, presentations and spreadsheets plugins were NOT read; that
  they are alike is assigned from their definition (next section).

Enabled by default (bootstrap/src/app/official-plugin-definitions.ts):
- android (lines 175 to 182) and ios (line 281 on): no defaultEnabled, so OFF until a setting
  turns the plugin on (the rule `enabledPlugins[id] ?? defaultEnabled`, comment at line 396).
- documents, pdf, presentations, spreadsheets (lines 211 to 222): defaultEnabled: true. Each
  requires the built viewer runtime among its seed files (dist/server.mjs, line 70).

## Tools

Android and iOS: tools/tools.awk over the two src/mcp/server.ts (rows in plugin-tools.tsv); 23
and 20 names, equal to the number of registerTool( calls. Office: one registerTool call
(adapters/server.ts:126) inside a helper `register`, called 15 times; names from an awk over the
`register(` lines. plugin-tools.tsv holds for office only that one variable row.

Android (prefix android_):
- preflight: check SDK, adb, emulator, AVDs, Java, Gradle state
- discover_project: find Gradle root, modules, app ID, manifest, APKs
- create_app: create a minimal Compose app
- build_app: build with Gradle
- build_and_run: build, reuse or start a device, install, launch
- list_devices / list_avds: what adb sees / what the emulator command sees
- start_emulator / stop_emulator / create_avd: run, stop, create a virtual device
- install_app / launch_app / terminate_app / open_url: app control
- screenshot: PNG as image content
- logs: recent logcat
- ui_status / ui_describe / ui_resolve / ui_tap / ui_swipe / ui_type_text / ui_keyevent: UI
  automation through adb

iOS (prefix ios_):
- preflight: check macOS, Xcode, simctl, runtimes, optional UI backends
- list_simulators / boot_simulator / show_simulator: simulators
- discover_project / create_app / build_app / build_and_run: Xcode projects
- install_app / launch_app / terminate_app / open_url / screenshot / logs: app control
- ui_status / ui_tap / ui_swipe / ui_type_text / ui_button / ui_describe: UI through idb

Office, for the model:
- open_document: open a file in the viewer panel (model and app)
- read_document: a document or one location of it as text
- search_document: search in a document (from its name; description not printed)
- show_in_viewer: scroll the panel to places
- get_view: what the user is looking at
Office, for the panel (app) only:
- begin_file_import (from its name), write_file_import, finish_file_import, cancel_file_import
- list_documents, load_document and check_document (both from their names), get_viewer,
  report_view, release_view

## What they need of the machine

External programs (grep for spawn, exec, execFile and the sets' `run` wrapper):

| program | file:line (first uses) |
|---|---|
| adb | android providers/device.ts:24, app.ts:19, avd.ts:84, device.ts:79 |
| emulator | android providers/avd.ts:28, preflight.ts:111 |
| avdmanager | android providers/avd.ts:101 |
| java | android providers/preflight.ts:86 |
| gradle or gradlew | android providers/build.ts:32, 107 |
| /usr/libexec/java_home (macOS) | android providers/sdk.ts:119 |
| which or where | android providers/sdk.ts:133 |
| xcrun simctl | ios providers/sim.ts:18 to 111, preflight.ts:38, screenshot.ts:27 |
| xcodebuild | ios providers/preflight.ts:30, project.ts:57, 115 |
| xcode-select | ios providers/preflight.ts:20 |
| open -a Simulator | ios providers/sim.ts:82 |
| idb | ios providers/ui.ts:34, 96, preflight.ts:56 |

GAP: android providers/avd.ts and screenshot.ts import spawn as spawnChild; the calls through
that name did not match the grep and what they start was not looked up. sdk.ts:84 runs a found
tool by path. office-runtime/src: no child_process import, no call of soffice, libreoffice,
pandoc or pdftoppm (grep, 0 lines).

Node builtins (grep of import lines):
- android and ios together: child_process, crypto, fs, fs/promises, os, path, url
- office: crypto, fs/promises, module, os, path, url

npm packages:
- android, ios (package.json dependencies): @modelcontextprotocol/server 2.0.0, zod 4.6.5
- office (import lines; its package.json has no "dependencies"): exceljs, fast-xml-parser, jszip,
  pdfjs-dist, @modelcontextprotocol/sdk, zod; vitest is imported by test files

## Platforms

- ios: NOTHING WORKS ON LINUX. Every tool path goes through xcrun, xcodebuild or idb;
  providers/preflight.ts:15 says ok only for darwin.
- android: PARTLY. providers/preflight.ts:43 reports ok only for darwin and win32, so Linux is
  marked not supported by the preflight; adb, emulator and Gradle are started by name and the
  other platform checks only choose file names (win32: lib/run.ts:107, sdk.ts:160 to 184,
  build.ts:103, project.ts:41; darwin: sdk.ts:118). Whether a tool refuses after a failed
  preflight was not read.
- office: YES by these greps: no process.platform or os.platform use in src.

## Size by file, logic and glue

Lines per file are column 5 of proposed-rows-plugin-servers.tsv. Assigned by rule from names,
with these read: office adapters/main.ts (entry glue: builds the owner, importer and server,
connects stdio, handles signals) and a slice of adapters/server.ts.

- android: src/mcp/server.ts 369 (registrations, the entry); providers/ 13 files (logic);
  lib/ path, result, run (helpers).
- ios: src/mcp/server.ts 376 (entry); providers/ 7 files (logic); lib/ 3 helpers.
- office: adapters/main.ts 53 (glue); adapters/server.ts 551 (tools and resources); adapters/
  files.ts and parse/ (file access and the parsers of docx, pptx, xlsx, pdf), app/documents.ts,
  domain/ and contract.ts (logic); kinds.ts, profile.ts, wording.ts, parsers.ts, assets.ts
  (small tables).

Not counted in the 47 files: the plugins' hooks, scripts, skills and templates, and
office-runtime/ui (the panel; deliverable 4, not done).

## The office runtime's server, for a ruling

Run 3. Paths are under apps/zcode-cli/packages/ of the original; "server.ts" is
office-runtime/src/adapters/server.ts. This section closes two gaps of run 2: the manifests of
pdf, presentations and spreadsheets are now read, and search_document, begin_file_import,
load_document and check_document are now described from their registrations, not their names.

### (a) Four plugins, four servers, one source

The `mcpServers` entry of each .zcode-plugin/plugin.json (printed by `jq -c .mcpServers`):

    documents:     {"documents":{"type":"stdio","command":"node","args":["${ZCODE_PLUGIN_ROOT}/dist/server.mjs"],"cwd":"${ZCODE_PROJECT_DIR}","env":{"ZCODE_WORKSPACE_ROOT":"${ZCODE_PROJECT_DIR}"}}}
    pdf:           the same entry under the key "pdf"
    presentations: the same entry under the key "presentations"
    spreadsheets:  the same entry under the key "spreadsheets"

So there are FOUR server processes, not one: each plugin has its own dist/server.mjs.
office-runtime/scripts/build.mjs builds it from the one source: it replaces src/profile.ts by the
plugin's name, title and kinds (lines 17 to 22, 74 to 80) and keeps in src/adapters/parsers.ts only
the lines tagged with those kinds (lines 81 to 87). The kinds come from the "office" key of each
plugin's package.json: documents docx, pdf pdf, presentations pptx, spreadsheets xlsx. All four
are defaultEnabled, so a default installation starts four processes with 5 model tools each
(assigned from the shared source: server.ts registers the same names whatever the kind).

### (b) The 5 tools the model can call (open_document is one of the 5)

Registrations in server.ts. Every result is ONE text content item (server.ts:95 to 98) plus
structuredContent; no image and no resource reference is returned by any of them.

| tool | input (zod) | what the text holds | lines |
|---|---|---|---|
| open_document (model and panel) | path: string 1..1000; at?: string up to 300 | "Opened PATH", optional "Showing: ...", the document outline, a hint to use read_document | 167 to 187 |
| read_document | anchor: string 1..1200 (path#location); cursor?: integer >= 0 | a heading (path, kind, revision), the blocks each prefixed by its location, "[end]" or "[more: ... cursor N]"; TABLES are GitHub markdown (domain/model.ts:96; docx.ts:127, pptx.ts:147, xlsx.ts:95) | 189 to 216 |
| search_document | path: string 1..1000; query: string 1..200; limit?: integer 1..100 (default 20) | case-insensitive hits, one line each: anchor and snippet | 218 to 246 |
| show_in_viewer | targets: 1..20 of {anchor, quote?: string up to 500}; note?: string up to 500 | the same outline text as open_document with "Showing"; its EFFECT is in the panel (scroll, highlight) | 248 to 273 |
| get_view | viewId?: string up to 300 | what the panel reports: open path, visible location, selection and its text, for xlsx the stored cells (cut at 4,096 bytes), age of the report; without a panel: "no document open" | 275 to 332 |

show_in_viewer and get_view exist for the panel: a terminal program has no viewer to scroll and no
report to read back. That is a description, not a ruling.

### (c) The parsers

Table: lanes/t24/office-imports.tsv (73 rows: file, line, specifier, class, type-only), written by
tools/office-imports.awk over the 20 source files. Package versions are the devDependencies of
office-runtime/package.json.

| kind | parser code of the server's own (lines) | npm packages it imports (version) |
|---|---|---|
| docx | parse/docx.ts 267, parse/ooxml.ts 166 | jszip 3.10.1, fast-xml-parser 5.11.2 (both through ooxml.ts) |
| pptx | parse/pptx.ts 248, parse/ooxml.ts 166 | jszip 3.10.1, fast-xml-parser 5.11.2 (both through ooxml.ts) |
| xlsx | parse/xlsx.ts 223, parse/ooxml.ts 166 | exceljs 4.4.0; jszip and fast-xml-parser through ooxml.ts |
| pdf | parse/pdf.ts 139, parse/dommatrix.ts 113, domain/cjk.ts 32 | pdfjs-dist 5.4.296 (legacy build and its worker) |

The server also imports @modelcontextprotocol/sdk 1.29.0 (server.ts:4, main.ts:3) and zod 4.6.5
(server.ts:5). No vendored parser file is imported: every relative or "#office/" specifier names a
file of the 20. dommatrix.ts is the server's own stand-in that pdf.js needs under Node (its head
comment). NOT MEASURED: the size of the four libraries; the original has no node_modules.
READ AT RUN TIME, for pdf only: main.ts:13 to 16 hands pdf.js the directories
dist/ui/pdfjs/cmaps and dist/ui/pdfjs/standard_fonts, which build.mjs:44 to 51 copies from
pdfjs-dist. These data files are no file of the original's tree.

### (d) The 10 tools only the panel calls (visibility ["app"])

NO WORK FOR A TERMINAL PROGRAM, which has no panel (the descriptions are the registrations'):

| tool | server.ts | what it does |
|---|---|---|
| begin_file_import | 335 | begin importing a user-selected file into a workspace copy (name, size) -> id |
| write_file_import | 352 | append a base64 chunk at an offset |
| finish_file_import | 372 | finish and return the workspace copy's path |
| cancel_file_import | 385 | remove an incomplete import |
| list_documents | 401 | list the workspace's documents of the plugin's kinds for the file picker |
| load_document | 414 | a document's info and a handle (token, bytes, chunks) for reading the bytes to render |
| check_document | 428 | the current revision, to see that the file changed on disk |
| get_viewer | 442 | which document the panel should show |
| report_view | 455 | record the user's location and selection (get_view reads it) |
| release_view | 477 | drop a view's report (name and registration line; its body not read) |

The three resources (panel, assets, file; server.ts:493 to 550, by grep for registerResource) are
also the panel's.

### (e) For the ruling

`awk -F'\t' -f tools/office-split.awk proposed-rows-plugin-servers.tsv`. The panel line ranges are
assigned by hand (server.ts from 334, files.ts from 164, documents.ts 165 to 233, assets.ts).

| part | files | lines | what it is in the port |
|---|---|---|---|
| server logic for the model's tools | 13 | 1,394 | a Rust MCP server holds it (includes the registrations and the text of show_in_viewer and get_view) |
| own parser code that calls the libraries | 5 | 1,043 | Rust, if the libraries are replaced; JavaScript beside them, if they stay |
| DOMMatrix stand-in for pdf.js | 1 | 113 | needed only while pdf.js runs |
| panel only | 4 (some shared with the first row) | 426 | no terminal use |
| total | 20 | 2,976 | |

Parser libraries (size not measured): jszip 3.10.1, fast-xml-parser 5.11.2, exceljs 4.4.0,
pdfjs-dist 5.4.296. THE CATCH FOR THE RULING: the plan's JavaScript exceptions are the workflow
engine and the plugins' payload scripts. A parser library under an external `bun` is neither, and
5 of the parser files (1,043 lines) sit between those libraries and the server's logic: leaving a
library to `bun` leaves its caller there too, or needs a bridge the original does not have.

## The Android set's own child starts (run 3)

Closes the gap of run 2 on the calls through `spawnChild`. Paths are under
android-emulator-plugin/src/. Found by grep for spawn, spawnChild, execFile, exec, fork and
child_process over src, hooks and scripts (nothing in hooks or scripts), then for the calls of
the wrapper `run` (lib/run.ts:18; it starts through spawn at lines 76 to 94, shell: false,
timeout 120,000 ms by default with SIGTERM; on win32 a .bat or .cmd goes through cmd.exe).

Direct starts, not through `run`:

| file:line | program and arguments |
|---|---|
| providers/avd.ts:66 | emulator -avd NAME (stdio ignored, child.unref: it outlives the call) |
| providers/screenshot.ts:34 | adb -s SERIAL exec-out screencap -p |

Through `run`:

| file:line | program and arguments |
|---|---|
| providers/app.ts:19 | adb -s SERIAL install -r APK |
| providers/avd.ts:28 | emulator -list-avds |
| providers/avd.ts:84 | adb -s SERIAL emu kill |
| providers/avd.ts:101 | avdmanager create avd --name N --package P [--device D] [--force], "no" on stdin |
| providers/avd.ts:183 | adb -s SERIAL emu avd name |
| providers/build.ts:32 | gradlew (or gradle) :MODULE:assembleVARIANT |
| providers/build.ts:107 | gradle wrapper --gradle-version 8.9 |
| providers/device.ts:24 | adb devices -l |
| providers/device.ts:79 | adb -s SERIAL shell COMMAND (the helper adbShell, below) |
| providers/logs.ts:18 | adb -s SERIAL logcat -d -v time -t LINES |
| providers/preflight.ts:86 | java -version (JAVA_HOME/bin/java when a home is found) |
| providers/preflight.ts:111 | emulator -accel-check |
| providers/sdk.ts:84 | a found tool with its version arguments: adb version, emulator -version, sdkmanager --version, avdmanager list avd (preflight.ts:66 to 72) |
| providers/sdk.ts:119 | /usr/libexec/java_home -v VERSION (macOS) |
| providers/sdk.ts:133 | which NAME (win32: where NAME) |

Commands inside `adb shell`: getprop sys.boot_completed (device.ts:93); uiautomator dump
/sdcard/window.xml and cat of it (ui.ts:57, 62); input tap, swipe, text, keyevent (ui.ts:89,
101, 127, 133); am start -W -n APP/ACTIVITY or monkey -p APP ... 1 (app.ts:31, 36); am
force-stop (app.ts:47); am start -a android.intent.action.VIEW -d URL (app.ts:54).

One program is new against the table of run 2: sdkmanager (version check only). Whether a tool
refuses on Linux after a failed preflight was not read.
