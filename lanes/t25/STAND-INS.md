# What the port already has, by name: the queue judged by names and reach

Written whole by lanes/t25/ready.c at commit 74555fb:
`tcc -Wall -Werror -run lanes/t25/ready.c ROOT REPO lanes/t25 74555fb`.
Inputs: lanes/t24/PORT-QUEUE.tsv, lanes/t24/replacement-needs.tsv, lanes/t25/stand-ins.tsv, crates/zc-services/Cargo.toml, the queue's files of the original.
Tables: stand-in-ready.tsv (one row per queue file), stand-in-shopping.tsv (one row per name that is not usable), stand-in-counts.tsv (own counts beside the others).

## The rule

A name is usable when its verdict is HAS-STD, or HAS with reach std or lib. A file is READY BY NAMES when every name it uses is usable and it waits on no skeleton (queue columns 11 and 13) and on no file of no row (column 15). The queue's column 17 (modules judged whole) is replaced by the names.
Verdicts are run 6's and rest on doc comments, pairs and reads as stand-ins.tsv says per row; nothing was run.

REACH CORRECTED: zc-libs IS ALREADY in the [dependencies] of zc-services (with zc-rt, zc-shared, zc-provider, zc-provider-node, zc-net, zc-json, zc-schema, zc-regex). 2 rows that run 6 wrote as `outside` stand in a crate that is a dependency and are counted `lib` here: node:fs/watch (zc-provider-node, PARTLY) node:fs/FSWatcher (zc-provider-node, PARTLY).

## Sums

| set | files | lines |
|---|---|---|
| queue | 416 | 104204 |
| READY by modules (queue column 18) | 103 | 9496 |
| READY by names and reach | 107 | 9978 |
| of these: not READY by modules (gained) | 9 | 1027 |
| READY by modules, not by names and reach (lost) | 5 | 545 |
| READY by names if reach were no bar (PARTLY, NONE FOUND, NOT LOOKED UP still block) | 124 | 12517 |
| free of every wait on a name (skeleton waits aside), reach counted | 295 | 38126 |
| the same if reach were no bar | 341 | 75282 |
| files that use none of the 122 names | 262 | 30869 |

| worst verdict of a file's names | files | lines |
|---|---|---|
| NONE FOUND | 11 | 3238 |
| NOT LOOKED UP | 16 | 6842 |
| PARTLY | 48 | 18842 |
| OUT OF REACH | 46 | 37156 |
| OK (or no name) | 295 | 38126 |

## Shopping list, single names (first 20 of 69)

FREED: files whose ONLY unusable name is this one (they are free of every wait on a module if it stands). ALONE: of those, the files that wait on nothing else, so they become READY. USING: every file that uses it.

| rank | module | name | why | freed files | freed lines | alone files | alone lines | using files | using lines |
|---|---|---|---|---|---|---|---|---|---|
| 1 | node:path | join | outside | 17 | 18734 | 6 | 499 | 67 | 52970 |
| 2 | node:sqlite | DatabaseSync | PARTLY | 13 | 1642 | 5 | 545 | 18 | 2803 |
| 3 | node:path | extname | outside | 2 | 1229 | 1 | 138 | 4 | 2020 |
| 4 | node:util | isDeepStrictEqual | NOT LOOKED UP | 1 | 361 | 0 | 0 | 1 | 361 |
| 5 | node:path | resolve | outside | 1 | 357 | 0 | 0 | 30 | 16747 |
| 6 | node:child_process | spawnSync | PARTLY | 1 | 344 | 0 | 0 | 1 | 344 |
| 7 | node:path | dirname | outside | 2 | 341 | 1 | 283 | 36 | 31647 |
| 8 | node:child_process | spawn | PARTLY | 2 | 303 | 0 | 0 | 5 | 2752 |
| 9 | node:child_process | execFile | PARTLY | 3 | 260 | 0 | 0 | 4 | 727 |
| 10 | node:tls | rootCertificates | NOT LOOKED UP | 1 | 252 | 1 | 252 | 1 | 252 |
| 11 | node:path | relative | PARTLY | 1 | 97 | 0 | 0 | 15 | 8843 |
| 12 | node:path | normalize | outside | 1 | 57 | 1 | 57 | 5 | 924 |
| 13 | node:stream | Readable | NOT LOOKED UP | 1 | 46 | 1 | 46 | 1 | 46 |
| 14 | node:module | createRequire | NONE FOUND | 1 | 16 | 1 | 16 | 1 | 16 |
| 15 | node:fs/promises | rm | outside | 0 | 0 | 0 | 0 | 26 | 13564 |
| 16 | node:path | basename | outside | 0 | 0 | 0 | 0 | 15 | 10762 |
| 17 | node:sqlite | (dynamic import, no binding followed) | PARTLY | 0 | 0 | 0 | 0 | 6 | 6541 |
| 18 | node:fs/promises | cp | PARTLY | 0 | 0 | 0 | 0 | 4 | 5301 |
| 19 | node:fs/promises | access | PARTLY | 0 | 0 | 0 | 0 | 6 | 4298 |
| 20 | node:fs/promises | mkdtemp | outside | 0 | 0 | 0 | 0 | 6 | 3174 |

## Shopping list, by groups that move together

| group | unusable names | freed files | freed lines | alone files | alone lines | using files | using lines |
|---|---|---|---|---|---|---|---|
| path functions (node:path) | 17 | 43 | 35077 | 16 | 2096 | 95 | 62272 |
| sqlite (node:sqlite) | 4 | 13 | 1642 | 5 | 545 | 24 | 9344 |
| child processes (node:child_process) | 6 | 7 | 1146 | 0 | 0 | 12 | 4429 |
| node:util | 1 | 1 | 361 | 0 | 0 | 1 | 361 |
| node:tls | 1 | 1 | 252 | 1 | 252 | 1 | 252 |
| node:stream | 2 | 1 | 46 | 1 | 46 | 2 | 384 |
| node:module | 1 | 1 | 16 | 1 | 16 | 1 | 16 |
| promise file functions (node:fs/promises) | 12 | 0 | 0 | 0 | 0 | 33 | 17906 |
| operating system names (node:os) | 6 | 0 | 0 | 0 | 0 | 5 | 1651 |
| sync file functions (node:fs) | 6 | 0 | 0 | 0 | 0 | 8 | 1626 |
| node:zlib | 3 | 0 | 0 | 0 | 0 | 2 | 655 |
| chokidar | 2 | 0 | 0 | 0 | 0 | 1 | 343 |
| node:stream/promises | 1 | 0 | 0 | 0 | 0 | 1 | 318 |
| certificates (node-forge) | 5 | 0 | 0 | 0 | 0 | 1 | 83 |
| vitest | 1 | 0 | 0 | 0 | 0 | 1 | 55 |
| node:net | 1 | 0 | 0 | 0 | 0 | 0 | 0 |

## The groups taken one after the other

Each step takes the group that frees the most further lines (greedy; ties: the group more lines use, then the name).

| step | group | free files after | free lines after | READY files after | READY lines after |
|---|---|---|---|---|---|
| 1 | path functions (node:path) | 338 | 73203 | 123 | 12074 |
| 2 | promise file functions (node:fs/promises) | 362 | 86608 | 129 | 13278 |
| 3 | sqlite (node:sqlite) | 385 | 95897 | 135 | 13986 |
| 4 | child processes (node:child_process) | 395 | 99613 | 136 | 14694 |
| 5 | sync file functions (node:fs) | 402 | 100742 | 138 | 14986 |
| 6 | operating system names (node:os) | 406 | 102075 | 140 | 15543 |
| 7 | node:util | 407 | 102436 | 140 | 15543 |
| 8 | chokidar | 408 | 102779 | 141 | 15886 |
| 9 | node:stream/promises | 409 | 103097 | 142 | 16204 |
| 10 | node:zlib | 410 | 103414 | 142 | 16204 |
| 11 | node:stream | 412 | 103798 | 143 | 16250 |
| 12 | node:tls | 413 | 104050 | 144 | 16502 |
| 13 | certificates (node-forge) | 414 | 104133 | 145 | 16585 |
| 14 | vitest | 415 | 104188 | 145 | 16585 |
| 15 | node:module | 416 | 104204 | 146 | 16601 |
| 16 | node:net | 416 | 104204 | 146 | 16601 |

## Own counts beside replacement-needs.tsv

Own count: the 416 queue files only; comments, string bodies and import statements blanked; a name is used where its bound word stands in code, a call where `(` follows.
replacement-needs.tsv: sum of files 759, of call sites 1405. Own: files 709, call sites 1308. Names that differ in either number: 38 of 122 (0 not in that table); names with more files in the own count: 0; names with no use in the queue: 10.
Uses through a type-only import (file and name pairs): 36; they block like the others. Queue files with a dynamic import of a node module other than sqlite, whose names are not followed: 1.

The 15 names with the largest difference in files (all rows: stand-in-counts.tsv):

| module | name | own files | own calls | needs files | needs calls |
|---|---|---|---|---|---|
| node:sqlite | DatabaseSync | 18 | 2 | 23 | 7 |
| node:path | join | 67 | 324 | 71 | 360 |
| node:fs | existsSync | 19 | 44 | 22 | 51 |
| node:os | homedir | 23 | 26 | 25 | 29 |
| node:fs | mkdirSync | 4 | 4 | 6 | 7 |
| node:fs | renameSync | 0 | 0 | 2 | 3 |
| node:fs | rmSync | 0 | 0 | 2 | 2 |
| node:module | createRequire | 1 | 1 | 3 | 1 |
| node:path | resolve | 30 | 104 | 31 | 107 |
| node:fs/promises | mkdir | 35 | 71 | 36 | 72 |
| node:crypto | randomUUID | 27 | 56 | 28 | 57 |
| node:fs/promises | stat | 20 | 45 | 21 | 49 |
| node:fs/promises | rm | 26 | 39 | 27 | 44 |
| node:crypto | createHash | 29 | 38 | 30 | 39 |
| node:path | basename | 15 | 34 | 16 | 35 |

Never counted (stand-in-notnames.tsv), though run 6 lists them: node:fs/promises/stat.added node:fs/promises/stat.originalPath node:fs/promises/stat.removed. They are properties read from a local value that shares the name of an import.

## What this does not judge

Only the 122 names of the modules run 6 judged. A module the queue's run judged HAS whole (node:url, node:http and the others not in stand-ins.tsv) is taken as before, and its reach was NOT checked.
