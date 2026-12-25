# Port sheet: output-style (file layers 1 to 3)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 3, lines: 317 (service-order.tsv gives the node 317 lines); files of the node in no ledger row: 0.
- MISSING TODAY: 1 skeleton files (crates/zc-services/src/descriptors.rs); 0 outside modules with no replacement.
- Lines of files that wait on neither (through this directory's own files too): 0.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/output-style/outputStyle.ts (file layer 1)
2. packages/services/src/output-style/outputStyleService.ts (file layer 2)
3. packages/services/src/output-style/index.ts (file layer 3)

## packages/services/src/output-style/outputStyle.ts

(a) 44 lines; ledger id 1867; Rust file crates/zc-services/src/output_style/output_style.rs (skeleton)

(b) exports (kind name line):
- interface IOutputStyleService 5
- constant IOutputStyleService 42

(c) leans on:
- packages/services/src/descriptors.ts -> crates/zc-services/src/descriptors.rs [skeleton]: createServiceDescriptor
- packages/shared/src/channels.ts -> crates/zc-shared/src/channels.rs [ported]: ServiceChannels
- packages/shared/src/output-style.ts -> crates/zc-shared/src/output_style.rs [ported]: type OutputStyle, type OutputStyleConfig

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/output-style/outputStyleService.ts

(a) 271 lines; ledger id 1868; Rust file crates/zc-services/src/output_style/output_style_service.rs (skeleton)

(b) exports (kind name line):
- function createOutputStyleService 113

(c) leans on:
- packages/services/src/output-style/outputStyle.ts -> crates/zc-services/src/output_style/output_style.rs [skeleton]: type IOutputStyleService
- packages/shared/src/output-style.ts -> crates/zc-shared/src/output_style.rs [ported]: type OutputStyle, type OutputStyleConfig
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: access, mkdir, readFile, readdir, rm, writeFile
- outside node:fs [PARTLY crates/zc-libs/src/fsx.rs]: existsSync
- outside node:os [PARTLY crates/zc-libs/src/fsx.rs]: homedir
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: join

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- file system 13: access 1, existsSync 2, mkdir 3, readFile 2, readdir 1, rm 1, writeFile 3
- environment 3: homedir 1, process.env 2

## packages/services/src/output-style/index.ts

(a) 2 lines; ledger id 1866; Rust file crates/zc-services/src/output_style/index.rs (skeleton)

(b) exports (kind name line):
- interface IOutputStyleService 1; passed on from packages/services/src/output-style/outputStyle.ts
- function createOutputStyleService 2; passed on from packages/services/src/output-style/outputStyleService.ts

(c) leans on:
- packages/services/src/output-style/outputStyle.ts -> crates/zc-services/src/output_style/output_style.rs [skeleton]: IOutputStyleService
- packages/services/src/output-style/outputStyleService.ts -> crates/zc-services/src/output_style/output_style_service.rs [skeleton]: createOutputStyleService

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted
