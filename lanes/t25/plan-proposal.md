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
