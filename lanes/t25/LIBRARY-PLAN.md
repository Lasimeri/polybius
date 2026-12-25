# What the shared library crate must gain before the services are ported

RESTS ON: 14 items (14 of them with the body read) and 83 twins; 43 of the 97 writings were read, the other 54 are NOT READ and nothing is said of what they answer. Nothing was run. 17 names of run 6 are out of the services' reach or private: 15 have their item in the table, 2 stand in zc-services already, 0 NOT REACHED.

Written by lanes/t25/libplan.c at commit 74555fb: `tcc -Wall -Werror -run lanes/t25/libplan.c lanes/t25 74555fb`, after
`fnscan.c REPO lanes/t25` (candidates by name or doc comment) and `fncalls.c REPO lanes/t25` (call sites, crate table).
All rows: library-plan.tsv. Verdicts: plan-judged.tsv. Nothing of the port was compiled or run.

Candidates 159: items run 6 stands a node name for 14, twins (further writings) 83, not a writing 62.
Actions over items and twins: MOVE 13, FALLS to the library 25, READ FIRST 47, KEEP 12.

HOW CALLS ARE COUNTED (by names and paths, not by a compile): `name(` in the own file; `name(` in a file whose `use` binds it from that module; `module::name(` anywhere; the same through one `pub use`. Method calls and a function handed over as a value are not counted. Tests are apart. A private function is counted in its own file.
WHAT THE SEARCH CANNOT SEE: a writing under another name whose doc names no node function, and node behaviour written inline.

## The move list: the items run 6 stands a node name for

Whether each can move and what it calls that zc-libs lacks (read, not run):

| item | can move to zc-libs | calls that zc-libs lacks |
|---|---|---|
| zc-adapters:plugins/helpers.rs 201 | after a change | PluginError (as above); its ids::random_hex and libc are in zc-libs already |
| zc-adapters:plugins/helpers.rs 186 | after a change | PluginError (zc-adapters: moving it as it is would make a circle); return io::Result |
| zc-adapters:context/index.rs 154 | yes | standard library only |
| zc-libs:fsx.rs 234 | already there | - |
| zc-adapters:context/index.rs 145 | yes | standard library only |
| zc-adapters:context/index.rs 164 | yes | standard library only |
| zc-core:runtime/deps.rs 40 | yes | standard library only |
| zc-adapters:skills/roots.rs 263 | yes | standard library only |
| zc-core:tool/path_normalization.rs 126 | yes | posix_basename of its own file |
| zc-core:tool/path_normalization.rs 27 | yes | standard library only |
| zc-core:runtime/deps.rs 101 | yes | private normalize and normalize_segments of its own file |
| zc-core:tool/path_normalization.rs 33 | yes | private normalize_segments of its own file |
| zc-core:tool/path_normalization.rs 135 | yes | posix_resolve of its own file |
| zc-core:runtime/deps.rs 117 | yes | private normalize_segments of its own file |

| function | crate, file, line | signature | reach | calls (tests) | by crate | action | note |
|---|---|---|---|---|---|---|---|
| fs.mkdtemp | zc-adapters:plugins/helpers.rs 201 | `pub fn make_temporary_directory(prefix: &str) -> Result<String, PluginError> {` | outside | 4 (0) | zc-adapters 4 | MOVE | read: returns PluginError, calls zc_libs ids and libc; same split |
| fs.rm | zc-adapters:plugins/helpers.rs 186 | `pub fn remove_path(path: &str) -> Result<(), PluginError> {` | outside | 24 (1) | zc-adapters 21+t, zc-bootstrap 3 | MOVE | read: returns PluginError, move as io::Result and keep a wrapper here |
| os.arch | zc-adapters:context/index.rs 154 | `fn node_arch() -> &'static str {` | private | 1 (1) | zc-adapters 1+t | FALLS | read: falls to the library arch (which adds loong64, ppc64, ppc) |
| os.homedir | zc-libs:fsx.rs 234 | `pub fn home_dir() -> Option<PathBuf> {` | in reach | 13 (3) | polybius 4, zc-adapters 7+t, zc-libs 1+t, zc-services 1 | KEEP | read: already in the library, has the password database fallback |
| os.platform | zc-adapters:context/index.rs 145 | `fn node_platform() -> &'static str {` | private | 2 (1) | zc-adapters 2+t | FALLS | read: falls to the library platform |
| os.release | zc-adapters:context/index.rs 164 | `fn os_release() -> String {` | private | 1 (1) | zc-adapters 1+t | MOVE | read: std only |
| path.basename | zc-core:runtime/deps.rs 40 | `pub fn basename(path: &str) -> String {` | outside | 4 (1) | zc-bootstrap 1, zc-core 3+t | FALLS | read: falls to the library basename |
| path.dirname | zc-adapters:skills/roots.rs 263 | `pub fn dirname(path: &str) -> String {` | outside | 33 (2) | zc-adapters 25+t, zc-bootstrap 8 | MOVE | read: the library dirname |
| path.extname | zc-core:tool/path_normalization.rs 126 | `pub fn posix_extname(path: &str) -> String {` | outside | 2 (2) | zc-core 2+t | MOVE | read: the library extname |
| path.isAbsolute | zc-core:tool/path_normalization.rs 27 | `pub fn posix_is_absolute(path: &str) -> bool {` | outside | 10 (0) | zc-core 10 | MOVE | read: std only |
| path.join | zc-core:runtime/deps.rs 101 | `pub fn join(paths: &[&str]) -> String {` | outside | 11 (1) | zc-bootstrap 5, zc-core 6+t | MOVE | read: the library join |
| path.normalize | zc-core:tool/path_normalization.rs 33 | `pub fn posix_normalize(path: &str) -> String {` | outside | 5 (1) | zc-core 5+t | MOVE | read: the library normalize |
| path.relative | zc-core:tool/path_normalization.rs 135 | `pub fn posix_relative(from: &str, to: &str) -> String {` | outside | 8 (3) | zc-core 8+t | MOVE | read: the library relative, with a cwd resolve |
| path.resolve | zc-core:runtime/deps.rs 117 | `pub fn resolve_path(paths: &[&str]) -> String {` | outside | 11 (1) | zc-core 11+t | MOVE | read: the library resolve |

Their doc comments, first sentence:

- zc-adapters:plugins/helpers.rs 201: `mkdtemp(prefix)`: a new directory `<prefix>XXXXXX`, open to this user only.
- zc-adapters:plugins/helpers.rs 186: `rm(path, { force: true, recursive: true })`: a missing path is no error, a link is removed
- zc-adapters:context/index.rs 154: `os.arch()`.
- zc-libs:fsx.rs 234: The user's home directory like `os.homedir()`: `$HOME` when set and non-empty, otherwise the
- zc-adapters:context/index.rs 145: `process.platform`.
- zc-adapters:context/index.rs 164: `os.release()`.
- zc-core:runtime/deps.rs 40: `basename(path)` of `node:path` (POSIX, no extension argument): the last segment, trailing
- zc-adapters:skills/roots.rs 263: `path.dirname(path)` for POSIX paths.
- zc-core:tool/path_normalization.rs 126: `path.posix.extname`: from the last `.` of the base name, except a leading dot.
- zc-core:tool/path_normalization.rs 27: True for a POSIX absolute path (`path.posix.isAbsolute`).
- zc-core:runtime/deps.rs 101: `join(...paths)` of `node:path` (POSIX): the non-empty segments joined with `/`, then
- zc-core:tool/path_normalization.rs 33: `path.posix.normalize`: `.` and `..` segments resolved, repeated separators collapsed, a
- zc-core:tool/path_normalization.rs 135: `path.posix.relative(from, to)` for absolute paths.
- zc-core:runtime/deps.rs 117: `resolve(...paths)` of `node:path` (POSIX): from the right until a path is absolute, the

## The names of run 6 that are out of reach, and where each is

| module | name | verdict | item | state |
|---|---|---|---|---|
| node:path | join | HAS | crates/zc-core/src/runtime/deps.rs 101 | in the table |
| node:path | resolve | HAS | crates/zc-core/src/runtime/deps.rs 117 | in the table |
| node:path | dirname | HAS | crates/zc-adapters/src/skills/roots.rs 263 | in the table |
| node:fs/promises | rm | HAS | crates/zc-adapters/src/plugins/helpers.rs 186 | in the table |
| node:path | basename | HAS | crates/zc-core/src/runtime/deps.rs 40 | in the table |
| node:path | relative | PARTLY | crates/zc-core/src/tool/path_normalization.rs 135 | in the table |
| node:fs/promises | cp | PARTLY | crates/zc-services/src/paths.rs 390 | already in zc-services, no move |
| node:path | normalize | HAS | crates/zc-core/src/tool/path_normalization.rs 33 | in the table |
| node:fs/promises | mkdtemp | HAS | crates/zc-adapters/src/plugins/helpers.rs 201 | in the table |
| node:path | win32.normalize | PARTLY | crates/zc-services/src/paths.rs 271 | already in zc-services, no move |
| node:path | posix.join | HAS | crates/zc-core/src/runtime/deps.rs 101 | in the table |
| node:path | extname | HAS | crates/zc-core/src/tool/path_normalization.rs 126 | in the table |
| node:os | release | HAS | crates/zc-adapters/src/context/index.rs 164 | in the table |
| node:os | arch | HAS | crates/zc-adapters/src/context/index.rs 154 | in the table |
| node:os | platform | HAS | crates/zc-adapters/src/context/index.rs 145 | in the table |
| node:path | posix.isAbsolute | HAS | crates/zc-core/src/tool/path_normalization.rs 27 | in the table |
| node:path | posix | HAS | crates/zc-core/src/tool/path_normalization.rs 33 | in the table |

## Which crate depends on which (the `[dependencies]` of each Cargo.toml)

| crate | port crates |
|---|---|
| polybius | zc-term zc-net zc-rt zc-json zc-regex zc-schema zc-libs zc-aisdk zc-shared zc-contracts zc-core zc-adapters zc-bootstrap zc-cli zc-provider zc-provider-node zc-option-map zc-tui xksm |
| xksm | - |
| zc-adapters | zc-rt zc-json zc-schema zc-regex zc-shared zc-contracts zc-option-map zc-provider zc-dwf zc-cua zc-libs zc-net zc-aisdk |
| zc-aisdk | zc-rt zc-json zc-schema zc-net |
| zc-allow | - |
| zc-bootstrap | zc-rt zc-json zc-schema zc-regex zc-shared zc-contracts zc-provider zc-provider-node zc-adapters zc-core zc-i18n zc-dwf zc-libs zc-net |
| zc-cli | zc-rt zc-json zc-schema zc-regex zc-shared zc-contracts zc-shared-types zc-provider-node zc-adapters zc-core zc-i18n zc-bootstrap zc-services zc-tui zc-term zc-libs |
| zc-contracts | zc-rt zc-json zc-schema zc-regex zc-shared |
| zc-core | zc-rt zc-json zc-schema zc-regex zc-shared zc-contracts zc-shared-types zc-dwf zc-cua zc-libs zc-net |
| zc-cua | zc-rt |
| zc-dwf | zc-rt zc-json zc-schema zc-regex |
| zc-i18n | zc-rt zc-json zc-schema zc-regex zc-contracts |
| zc-json | - |
| zc-libs | zc-rt zc-regex |
| zc-net | zc-rt zc-json |
| zc-node-repl-host | zc-rt zc-json zc-schema zc-regex zc-shared zc-contracts zc-cua zc-libs zc-core |
| zc-option-map | zc-rt zc-json zc-schema zc-regex |
| zc-provider | zc-rt zc-json zc-schema zc-regex zc-shared zc-option-map zc-net |
| zc-provider-node | zc-rt zc-json zc-schema zc-regex zc-shared zc-provider zc-libs zc-net |
| zc-regex | - |
| zc-rt | - |
| zc-schema | zc-json zc-regex |
| zc-services | zc-rt zc-json zc-schema zc-regex zc-shared zc-provider zc-provider-node zc-libs zc-net |
| zc-shared | zc-rt zc-json zc-schema zc-regex zc-option-map zc-libs zc-net |
| zc-shared-types | - |
| zc-term | zc-rt |
| zc-testkit | zc-rt zc-json zc-net |
| zc-tui | zc-rt zc-json zc-schema zc-regex zc-libs zc-shared zc-contracts zc-i18n zc-term |

## The twins: writings per node function

| function | writings (items and twins) | of them out of the services' reach or private | call sites |
|---|---|---|---|
| fs.cp | 3 | 2 | 6 |
| fs.mkdtemp | 3 | 3 | 6 |
| fs.rm | 2 | 2 | 27 |
| os.arch | 4 | 4 | 3 |
| os.homedir | 5 | 4 | 22 |
| os.platform | 6 | 6 | 19 |
| os.release | 1 | 1 | 1 |
| path.basename | 10 | 10 | 41 |
| path.dirname | 12 | 12 | 56 |
| path.extname | 4 | 4 | 6 |
| path.isAbsolute | 2 | 2 | 11 |
| path.join | 17 | 15 | 177 |
| path.normalize | 10 | 10 | 25 |
| path.relative | 6 | 6 | 16 |
| path.resolve | 12 | 11 | 118 |

## Every writing, with its place

Two writings of one function are a pair. READ = READ, NOT RUN; the verdict is the note. NOT READ = found by name or doc comment only.

| function | crate, file, line | found by | body | verdict or note |
|---|---|---|---|---|
| fs.cp | zc-adapters:plugins/atomic_directory.rs 591 | doc | NOT READ | a cp, body not read |
| fs.cp | zc-services:data_root/migration.rs 152 | name | NOT READ | a tree copy, by name only |
| fs.cp | zc-shared:project_names.rs 253 | name | NOT READ | a tree copy, by name only |
| fs.mkdtemp | zc-adapters:plugins/helpers.rs 201 | both | READ | read: returns PluginError, calls zc_libs ids and libc; same split |
| fs.mkdtemp | zc-adapters:pdf/index.rs 248 | both | NOT READ | body not read |
| fs.mkdtemp | zc-core:hooks/configured_runner_input.rs 179 | name | NOT READ | by name only |
| fs.rm | zc-adapters:plugins/helpers.rs 186 | both | READ | read: returns PluginError, move as io::Result and keep a wrapper here |
| fs.rm | zc-adapters:plugins/atomic_directory.rs 581 | doc | NOT READ | rm with force only, a directory refused |
| os.arch | zc-adapters:context/index.rs 154 | both | READ | read: falls to the library arch (which adds loong64, ppc64, ppc) |
| os.arch | zc-core:environment.rs 18 | both | READ | read: the fullest arch mapping, the body to take |
| os.arch | zc-provider-node:zcode_builtin_cache_paths.rs 31 | both | READ | read: same mapping as environment |
| os.arch | zc-adapters:mcp/telemetry.rs 174 | both | NOT READ | returns the telemetry enum |
| os.homedir | zc-libs:fsx.rs 234 | both | READ | read: already in the library, has the password database fallback |
| os.homedir | zc-adapters:device/cli_device_mid.rs 76 | name | READ | read: the library home_dir, else / |
| os.homedir | polybius:chat_home.rs 34 | name | NOT READ | second home directory function, body not read |
| os.homedir | zc-adapters:skills/roots.rs 190 | both | READ | read: HOME else /, no password database |
| os.homedir | zc-core:tool/handlers/saved_workflows/store.rs 46 | both | READ | read: HOME else / |
| os.platform | zc-adapters:network/subprocess_env.rs 53 | both | READ | read: macos and windows mapped, no solaris arm |
| os.platform | zc-adapters:auth/credential_cipher.rs 133 | both | READ | read: macos and windows mapped, no solaris arm |
| os.platform | zc-adapters:context/index.rs 145 | both | READ | read: falls to the library platform |
| os.platform | zc-core:environment.rs 31 | both | READ | read: the fullest platform mapping, the body to take |
| os.platform | zc-provider-node:zcode_builtin_cache_paths.rs 22 | both | READ | read: keeps windows as windows, as its doc says the original does |
| os.platform | zc-adapters:mcp/telemetry.rs 191 | both | NOT READ | returns the telemetry enum |
| os.release | zc-adapters:context/index.rs 164 | both | READ | read: std only |
| path.basename | zc-adapters:skills/roots.rs 274 | both | READ | read: same answers as basename |
| path.basename | zc-adapters:fs/index.rs 726 | name | NOT READ | by name only |
| path.basename | zc-core:tool/path_normalization.rs 111 | both | READ | read: the body to take, it has the extension argument |
| path.basename | zc-core:runtime/deps.rs 40 | both | READ | read: falls to the library basename |
| path.basename | zc-shared:workspace_hook_config.rs 822 | both | READ | read: same answers as basename |
| path.basename | zc-adapters:storage/session_store/migration_runner.rs 481 | both | READ | read: DIFFERS on /.. |
| path.basename | zc-libs:glob.rs 424 | both | NOT READ | private, already in the library crate |
| path.basename | zc-core:tool/handlers/fill_workflow_hole.rs 128 | doc | NOT READ | basename with an extension |
| path.basename | zc-core:tool/handlers/read_pdf.rs 435 | both | NOT READ | body not read |
| path.basename | zc-tui:app_shiki_highlighter.rs 146 | both | NOT READ | body not read |
| path.dirname | zc-adapters:skills/roots.rs 263 | both | READ | read: the library dirname |
| path.dirname | zc-adapters:storage/session_store/migration_runner.rs 472 | both | READ | read: DIFFERS on an empty text and on slashes alone |
| path.dirname | zc-core:subagent/runner.rs 1673 | name | NOT READ | by name only |
| path.dirname | zc-libs:fsx.rs 905 | name | NOT READ | private, by name only |
| path.dirname | zc-shared:workspace_hook_config.rs 811 | both | READ | read: same on the five cases |
| path.dirname | zc-adapters:commands/roots.rs 212 | both | NOT READ | takes a Path |
| path.dirname | zc-adapters:context/index.rs 447 | both | NOT READ | takes a Path, documented for absolute normalized paths only |
| path.dirname | zc-adapters:fs/index.rs 730 | name | NOT READ | by name only |
| path.dirname | zc-adapters:storage/session_store/sqlite_session_store.rs 322 | name | NOT READ | by name only, returns a Path |
| path.dirname | zc-core:tool/handlers/bash_git_runtime_safety.rs 151 | both | NOT READ | takes a Path |
| path.dirname | zc-core:tool/path_normalization.rs 88 | both | READ | read: DIFFERS from the dirname at roots on //a and a//b |
| path.dirname | zc-shared:workspace_hook_mutation.rs 113 | name | NOT READ | by name only |
| path.extname | zc-adapters:workflow/index.rs 586 | both | NOT READ | body not read |
| path.extname | zc-core:tool/path_normalization.rs 126 | both | READ | read: the library extname |
| path.extname | zc-adapters:fs/index.rs 1155 | name | NOT READ | by name only |
| path.extname | zc-tui:app_shiki_highlighter.rs 152 | doc | NOT READ | extname without the dot |
| path.isAbsolute | zc-core:tool/path_normalization.rs 27 | both | READ | read: std only |
| path.isAbsolute | zc-shared:conversation_preview_artifacts.rs 409 | name | NOT READ | by name only |
| path.join | zc-adapters:skills/roots.rs 237 | both | READ | read: two-argument form of join |
| path.join | zc-services:paths.rs 102 | both | READ | read: same answers as join |
| path.join | zc-core:runtime/deps.rs 101 | both | READ | read: the library join |
| path.join | zc-core:subagent/runner.rs 1645 | both | NOT READ | body not read |
| path.join | zc-services:data_root/ownership.rs 27 | both | NOT READ | body not read |
| path.join | zc-shared:sqlite_migrations/backup.rs 61 | both | NOT READ | body not read |
| path.join | zc-core:tool/handlers/saved_workflows/store.rs 55 | both | NOT READ | body not read |
| path.join | zc-provider-node:zcode_builtin_cache_paths.rs 142 | both | READ | read: same answers as join |
| path.join | zc-shared:node/official_plugin_cache.rs 26 | both | NOT READ | body not read |
| path.join | zc-adapters:workflow/index.rs 546 | both | NOT READ | takes a Path |
| path.join | zc-adapters:exec/bash_shell_provider.rs 243 | both | NOT READ | body not read |
| path.join | zc-core:runtime/helpers/plan_file_continuity.rs 226 | both | NOT READ | body not read |
| path.join | zc-shared:sqlite_migrations/backup_volumes.rs 84 | both | NOT READ | body not read |
| path.join | zc-shared:sqlite_migrations/restore.rs 37 | both | NOT READ | body not read |
| path.join | zc-adapters:mcp/network.rs 178 | name | NOT READ | by name only; takes a windows flag |
| path.join | zc-adapters:skills/roots.rs 243 | doc | READ | read: private body of join |
| path.join | zc-shared:workspace_hook_config.rs 776 | both | READ | read: DROPS a trailing slash |
| path.normalize | zc-core:tool/path_normalization.rs 33 | both | READ | read: the library normalize |
| path.normalize | zc-adapters:fs/index.rs 512 | both | NOT READ | body not read |
| path.normalize | zc-adapters:storage/fs_fault_injection.rs 156 | name | NOT READ | by name only |
| path.normalize | zc-adapters:workflow/index.rs 552 | both | NOT READ | body not read |
| path.normalize | zc-provider-node:zcode_builtin_cache_paths.rs 155 | both | READ | read: same answers as normalize |
| path.normalize | zc-adapters:mcp/network.rs 184 | doc | NOT READ | takes a windows flag |
| path.normalize | zc-shared:workspace_hook_config.rs 751 | both | READ | read: DROPS a trailing slash, its doc says so |
| path.normalize | zc-tui:app_tool_path_display.rs 63 | both | NOT READ | body not read |
| path.normalize | zc-core:runtime/deps.rs 72 | name | READ | read: same answers as posix_normalize |
| path.normalize | zc-shared:node/gen_ui_paths.rs 16 | name | NOT READ | by name only |
| path.relative | zc-core:tool/path_normalization.rs 135 | both | READ | read: the library relative, with a cwd resolve |
| path.relative | zc-adapters:plugins/helpers.rs 148 | both | READ | read: same algorithm as posix_relative |
| path.relative | zc-adapters:commands/index.rs 405 | both | NOT READ | takes Path values |
| path.relative | zc-core:subagent/computer_use_policy.rs 206 | both | NOT READ | body not read |
| path.relative | zc-shared:workspace_hook_digest.rs 488 | both | NOT READ | body not read |
| path.relative | zc-tui:app_tool_path_display.rs 91 | both | NOT READ | body not read |
| path.resolve | zc-adapters:skills/roots.rs 205 | both | READ | read: two-argument form of resolve |
| path.resolve | zc-adapters:context/index.rs 454 | both | READ | read: takes a Path, returns a PathBuf; a shape of its own |
| path.resolve | zc-core:runtime/deps.rs 117 | both | READ | read: the library resolve |
| path.resolve | zc-shared:workspace_hook_config.rs 791 | both | READ | read: same answers as resolve |
| path.resolve | zc-adapters:storage/workspace_hook_trust_store.rs 187 | both | NOT READ | takes Paths |
| path.resolve | zc-cli:cwd.rs 16 | both | NOT READ | body not read |
| path.resolve | zc-core:tool/path_normalization.rs 58 | both | READ | read: no cwd for a relative base |
| path.resolve | zc-bootstrap:workspace_hook_trust_cli.rs 422 | both | NOT READ | body not read |
| path.resolve | zc-services:data_root/migration.rs 58 | name | NOT READ | by name only |
| path.resolve | zc-core:subagent/profile.rs 407 | both | NOT READ | takes a Path |
| path.resolve | zc-tui:app_tool_path_display.rs 81 | both | NOT READ | body not read |
| path.resolve | zc-provider-node:zcode_builtin_provider_config_source.rs 93 | both | NOT READ | body not read |

## Do the twins answer the same: READ, NOT RUN

Every cell below is derived from reading the body; no line of the port was run. join, resolve and dirname are the three functions whose writings have the most call sites; basename and normalize are added.

| function | writing | empty | slashes /// | trailing a/b/ | relative a/b | root /.. | other |
|---|---|---|---|---|---|---|---|
| join | zc-core deps.rs join | . | / | a/b/ | a/b | / | - |
| join | zc-adapters roots.rs join, join_all | . | / | a/b/ | a/b | / | - |
| join | zc-services paths.rs join | . | / | a/b/ | a/b | / | - |
| join | zc-provider-node join_path | . | / | a/b/ | a/b | / | - |
| join | zc-shared workspace_hook_config join_path | . | / | a/b | a/b | / | drops every trailing slash |
| resolve | zc-core path_normalization posix_resolve, base /w | /w | / | /w/a/b | /w/a/b | / | a relative base is taken as under /, not under the cwd |
| resolve | zc-core deps.rs resolve_path, base /w | /w | / | /w/a/b | /w/a/b | / | a relative base is under the cwd |
| resolve | zc-adapters roots.rs resolve_path, base /w | /w | / | /w/a/b | /w/a/b | / | a relative base is under the cwd |
| resolve | zc-shared workspace_hook_config resolve_path, base /w | /w | / | /w/a/b | /w/a/b | / | a relative base is under the cwd |
| resolve | zc-adapters context resolve, one Path | cwd | / | cwd/a/b | cwd/a/b | / | one argument only |
| dirname | zc-adapters roots.rs dirname | . | / | a | a | / | //a gives //; a//b gives a/ |
| dirname | zc-core path_normalization posix_dirname | . | / | a | a | / | //a gives /; a//b gives a |
| dirname | zc-shared workspace_hook_config dirname | . | / | a | a | / | //a gives /; a//b gives a/ |
| dirname | zc-adapters migration_runner parent_dir | (empty) | /// | a | a | / | DIFFERS on the first two |
| dirname | zc-adapters context dirname (Path) | (empty) | /// | a | a | / | a bare name gives an empty path, not . |
| basename | zc-core deps.rs basename | (empty) | (empty) | b | b | .. | - |
| basename | zc-adapters roots.rs basename | (empty) | (empty) | b | b | .. | - |
| basename | zc-core path_normalization posix_basename | (empty) | (empty) | b | b | .. | has the extension argument |
| basename | zc-shared workspace_hook_config basename | (empty) | (empty) | b | b | .. | - |
| basename | zc-adapters migration_runner base_name | (empty) | (empty) | b | b | (empty) | DIFFERS on /.. |
| normalize | zc-core path_normalization posix_normalize | . | / | a/b/ | a/b | / | - |
| normalize | zc-core deps.rs normalize | . | / | a/b/ | a/b | / | private |
| normalize | zc-provider-node normalize_path | . | / | a/b/ | a/b | / | - |
| normalize | zc-shared workspace_hook_config normalize_path | . | / | a/b | a/b | / | drops every trailing slash |

"(empty)" is the empty text. What node itself answers was not probed here: where a row says DIFFERS, it differs from the other writings.

## The proposal, to be ruled on line by line

Caller counts for every item named here are in the move list above and in library-plan.tsv. zc-libs depends on zc-rt and zc-regex only; every crate that holds a writing below already depends on zc-libs (crate table), so no line makes a circle. zc-libs is ALREADY in the manifest of zc-services: no manifest line is needed.

### P1. A new module zc-libs `posix_path` (node:path)

Two designs: (a) move zc-core's path_normalization.rs whole: fewest edits, but its dirname differs from node on doubled separators (by the doc of the dirname at roots) and its resolve takes no cwd; (b) assemble one module from the best read body of each function. Proposed: (b).

| line | function of the library | body taken from | change on the way |
|---|---|---|---|
| P1.1 | normalize | zc-core tool/path_normalization.rs posix_normalize | none |
| P1.2 | join(&[&str]) | zc-core runtime/deps.rs join | none |
| P1.3 | resolve(&[&str]) | zc-core runtime/deps.rs resolve_path | name |
| P1.4 | dirname | zc-adapters skills/roots.rs dirname | none |
| P1.5 | basename(path, ext) | zc-core tool/path_normalization.rs posix_basename | name |
| P1.6 | extname | zc-core tool/path_normalization.rs posix_extname | name |
| P1.7 | is_absolute | zc-core tool/path_normalization.rs posix_is_absolute | name |
| P1.8 | relative | zc-core tool/path_normalization.rs posix_relative | WRITTEN CHANGE: resolve both ends against the cwd (node does); today both port writings resolve against / |

P1.9 The old names stay as one-line re-exports or wrappers in zc-core and zc-adapters, so that no call site changes in this step (two porting lanes edit those crates).
P1.10 The twins marked F in the move list fall to the library's function in a later step, each with the difference said in its row. The twins marked R are not to be touched before their bodies are read. The twins marked K stay.
P1.11 The win32 family (win32.join, win32.normalize, win32.isAbsolute, win32 as a whole): the services use it; on the port's one system (POSIX) the header of zc-core's path_normalization.rs says the Windows branch is not carried. RULING NEEDED: ban it as Windows-only in the porting brief, or write it. Not proposed here.

### P2. A new module zc-libs `os` (node:os and process)

| line | function | body taken from |
|---|---|---|
| P2.1 | platform() | the mapping of zc-core environment.rs node_platform (win32, darwin, sunos) |
| P2.2 | arch() | the mapping of zc-core environment.rs node_arch |
| P2.3 | release() | zc-adapters context/index.rs os_release |
| P2.4 | homedir: NOTHING NEW | zc-libs fsx::home_dir already stands and is in reach; the "else /" twins differ from it when HOME is unset |

P2.5 The provider-node platform function keeps windows as windows on purpose (its doc): it stays.

### P3. zc-libs `fsx` gains (node:fs/promises)

P3.1 remove_path(path) returning io::Result, from zc-adapters plugins/helpers.rs remove_path; the adapters' function stays as the wrapper that makes a PluginError, its callers unchanged.
P3.2 make_temporary_directory(prefix) returning io::Result, same split.
P3.3 cp: WRITTEN NEW with the options recursive, errorOnExist and force. The port holds tree copies (adapters atomic_directory copy_path, services data_root copy_tree, shared project_names copy_tree): NOT READ, so none is proposed as the body.

### P4. The names of the shopping list's first twenty lines that are PARTLY or NONE FOUND

Shapes: one Read of the original at the heaviest use (or the grep lines, where said). "Stands" quotes run 6's verdict table and signature lines, nothing was run.

| line | name | what the services use of it | proposed |
|---|---|---|---|
| P4.1 | DatabaseSync, and the dynamic import of node:sqlite | session/tasksDatabase/migrations.ts 170-243: a handle type; db.prepare(sql).all() and .get() with positional parameters, db.exec(sql); rows read by column name; the handle handed to a migration runner | NO library writing: zc-services already depends on rusqlite and zc-shared (run 6: a connection trait in sqlite_migrations). Rule one convention for the services before their lane starts |
| P4.2 | spawnSync | process/processTreeSnapshot.ts 74-117: program, argument list, {encoding utf8, timeout, windowsHide}; reads result.error, signal, status, stdout | zc-rt child run_child (in reach): ChildOutput has status, signal, stdout, timed_out. Likely no writing; the porting lane checks the timeout |
| P4.3 | spawn | git/providers/gitCommandProvider.ts 113-184: {cwd, env, stdio ignore/pipe/pipe}; output by chunks, kill then forced kill after a grace time, unref of an orphan | zc-rt child (run_child_with, ChildKiller, KillPolicy are declared); whether unref of an orphan has a counterpart was NOT checked |
| P4.4 | execFile | process/processResourceSampler.ts 196 and 253, through the file's own wrapper (line 191): program, args, {timeout, maxBuffer, abort signal}; reads error and stdout | run_child with max_output_bytes; the abort signal was NOT checked |
| P4.5 | relative | skills/skillsService.ts 677 and 1219 (grep lines): relative(root, resolved) of two paths | P1.8 |
| P4.6 | createRequire | nodeRequire.ts (whole, 16 lines): makes a require; the grep lines show it loads node:sqlite | NOTHING to write: no Rust counterpart is needed |
| P4.7 | cp | settings-sync/settingsSyncService.ts 556-631: cp(source, target, {recursive: true, errorOnExist: true, force: false}), once without recursive | P3.3 |
| P4.8 | access | grep lines in 6 files: await access(path) as an existence test, once with constants.F_OK | NO writing: std::fs::metadata |

The three NOT LOOKED UP names among the first twenty (isDeepStrictEqual, rootCertificates, Readable) belong to deliverable 3.
