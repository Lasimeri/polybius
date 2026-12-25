## File by file

Written by `lanes/t25/files.c` (run 4), spliced in by `lanes/t25/section.awk`:

    tcc -Wall -Werror -run L/files.c ROOT lanes/t24/tools/pkg.jq R/ledger/port.tsv \
        L/service-order-files.tsv L/service-order.tsv L
    awk -v sec=L/service-files-section.md -v out=L/SERVICES-PLAN.md -f L/section.awk L/SERVICES-PLAN.md

SCOPE: the 423 files of the ledger's crate zc-services, 105496 lines. Not the scope of the
sections above (every non-test file of packages/services/src).

- Edges (file imports file): 1038, of them value 644, type only 394. Through a whole-module
  import 15, from a re-export statement 161 (first import of the pair).
- Components: 422. Of more than one file: 1 (2 files); by value edges alone: 0 (0 files).
- Unresolved: 0 specifiers and 36 names not found, against 21157 resolved import items:
  0.170 percent.
- Imports that are no edge, summed over files (distinct per file): other ledger files 2968,
  files in no row 128, npm packages 35, node builtins 351.
- Dynamic or whole import() items: 70, of them in a type position only: 69.
- Against the ledger today: rows whose column 6 differs 422, column 7 2, column 8 376.

### Layers of files

The ledger's column 8 would be 82 plus the layer (highest layer outside zc-services: 81).

| layer | files | lines | files (value edges alone) | lines (value edges alone) |
|---|---|---|---|---|
| 0 | 147 | 14884 | 220 | 24427 |
| 1 | 103 | 12379 | 108 | 19495 |
| 2 | 83 | 26233 | 48 | 18629 |
| 3 | 38 | 10282 | 24 | 17609 |
| 4 | 27 | 8429 | 14 | 5282 |
| 5 | 16 | 14895 | 6 | 10022 |
| 6 | 6 | 8362 | 2 | 6771 |
| 7 | 2 | 6771 | 1 | 3261 |
| 8 | 1 | 3261 | 0 | 0 |

### Layer 0, the first that can be ported

147 files, 14884 lines import none of the 423. 125 of them are imported by another of the 423.
They may still wait on files outside this set (service-file-outside.tsv).

### Components of more than one file

The closing edges (file, line, name) are in service-file-components.tsv.

| graph | component | files | lines | edges |
|---|---|---|---|---|
| all | 1950 | 2 | 696 | 2 |

| graph | component | file | lines |
|---|---|---|---|
| all | 1950 | highspeed/highspeedCardService.ts | 391 |
| all | 1950 | highspeed/highspeedHttpTransport.ts | 305 |

### The circle project-storage, session, zcode-agent

Between FILES: NONE (no component holds files of two of the three).
Between these three DIRECTORIES: a circle with all edges, a circle with value edges alone.
File edges from one of the three to another: 25, made by 24 import statements; statements that
open the directory circle when cut alone: 1. The edges of those statements:
- cut opens it: session/taskIndexRepo.ts:26 imports ProjectMigrationContext from project-storage/contract.ts (type).
- cut opens it: session/taskIndexRepo.ts:26 imports projectStorage from project-storage/index.ts (value).

### Where file layers contradict directory layers

The ten directories whose files lie furthest apart (all directories: service-file-dirs.tsv).
The directory layer is run 3's (over all non-test files).

| directory | files | lines | lowest | highest | spread | directory layer |
|---|---|---|---|---|---|---|
| zcode-agent | 37 | 21997 | 0 | 7 | 7 | 7 |
| project-storage | 14 | 1363 | 0 | 7 | 7 | 7 |
| git | 15 | 4778 | 0 | 6 | 6 | 3 |
| bot-project-runtime | 4 | 226 | 0 | 6 | 6 | 9 |
| session | 46 | 14450 | 0 | 5 | 5 | 7 |
| bots | 39 | 15315 | 0 | 5 | 5 | 10 |
| orcarouter | 7 | 1267 | 0 | 5 | 5 | 7 |
| model-provider | 27 | 5136 | 0 | 4 | 4 | 6 |
| storage | 14 | 1151 | 0 | 4 | 4 | 0 |
| cua-permission-broker | 11 | 2027 | 0 | 4 | 4 | 3 |
