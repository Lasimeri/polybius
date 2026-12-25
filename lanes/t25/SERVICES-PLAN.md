# The services the screens wait on: order, kinds, sums (lane t25, run 3)

Every number is written by `lanes/t25/plan.awk` from the tables of `lanes/t25/order.c`
(L = lanes/t25, ROOT = the original's root, R = the port's repository):

    tcc -Wall -Werror -run L/order.c ROOT lanes/t24/tools/pkg.jq R/ledger/port.tsv R \
        L/service-use.tsv L/service-need.tsv L
    awk -F'\t' -v out=L/SERVICES-PLAN.md -f L/plan.awk L/service-order.tsv \
        L/service-edges.tsv L/service-external.tsv L/proposed-rows-services.tsv

SCOPE: the non-test files of packages/services/src: 486 files, 127450 lines, in 75 nodes.
A node is a directory; each file standing directly in src is its own node `(root)/NAME`.
Type imports and re-exports count as imports.

## Sums

- Nodes that some screen reaches (closure areas of service-need.tsv): 43 with 109821 lines.
- SUM 1: FEATURE nodes some screen reaches, banned files taken out: 38 nodes, **95330 lines**.
- The same, counting only nodes a screen file names directly: 34 nodes, 94399 lines.
- Reached but not FEATURE: GLUE 1 nodes, 61 lines net of banned.
- Reached but not FEATURE: ACCOUNT 2 nodes, 2631 lines net of banned.
- Reached but not FEATURE: BANNED 2 nodes, 1194 lines net of banned.
- SUM 2 (only the files that the used members reach): NOT GIVEN. The tool works file by
  file; it cannot tell which imports of an implementation file serve which member.
  Deliverable 1 also gives only a lower bound of the used members (WHOLE hand-ons).

## Kinds (ASSIGNED BY RULE)

Rule, first that holds: BANNED = more than half of the lines in files banned by path;
ACCOUNT = node name, or files holding half of the lines, match the account words ACC_RE
of order.c (matched on the PATH; vendor words in text are counted, not used by the rule);
GLUE = at least 0.15 of the code lines import packages/rpc or name a channel or proxy
call (GLUE_RE); else FEATURE.

| kind | nodes | lines | of them banned |
|---|---|---|---|
| GLUE | 1 | 61 | 0 |
| ACCOUNT | 3 | 3992 | 867 |
| FEATURE | 68 | 117247 | 5231 |
| BANNED | 3 | 6150 | 4956 |

Nodes with a glue share of at least 0.15: 1; 0.10: 3; 0.05: 8. The service directories
are not a pass-through layer: the process boundary is made in other packages.

CHECK: 8 nodes, one Read each of the first 100 lines of the largest file (chosen: every
node of a kind other than FEATURE that is the largest of its kind, and 5 large FEATURE ones).
Wrong: 0 of 8. Mixed: 2 of 8.
- right: window-project-directory GLUE (contracts and descriptors only), usage-stats BANNED
  (BigModel quota provider), oauth ACCOUNT, zcode-agent, bots, session FEATURE.
- mixed: model-provider FEATURE (logic, but vendor constants all through the file read);
  conversation-share FEATURE (logic, but it works against a hosted share service).

## The groups that import each other in a circle

- G19: project-storage session zcode-agent (97 files, 37810 lines)

The imports inside:
- project-storage -> session: 2 files (2 with a value import)
- project-storage -> zcode-agent: 1 files (1 with a value import)
- session -> project-storage: 1 files (1 with a value import)
- zcode-agent -> session: 4 files (3 with a value import)

## The order: layers

Layer 0 needs no other node; a node of layer n needs only lower layers (a circle counts
as one node). `screens` = SCREEN files that name a service of the node (direct), and in
how many areas. The column value_layer of service-order.tsv gives the same order with
type-only imports left out.

| layer | nodes | files | lines |
|---|---|---|---|
| 0 | 11 | 41 | 4717 |
| 1 | 14 | 42 | 7181 |
| 2 | 2 | 7 | 847 |
| 3 | 14 | 93 | 17097 |
| 4 | 4 | 10 | 1417 |
| 5 | 2 | 7 | 2328 |
| 6 | 1 | 29 | 5355 |
| 7 | 5 | 119 | 42270 |
| 8 | 9 | 47 | 9146 |
| 9 | 6 | 30 | 9492 |
| 10 | 4 | 58 | 23796 |
| 11 | 2 | 2 | 3388 |
| 12 | 1 | 1 | 416 |

### Layer 0
- (root)/paths.ts (1 f, 297 l, FEATURE, screens 0)
- (root)/descriptors.ts (1 f, 16 l, FEATURE, screens 0)
- fs (2 f, 530 l, FEATURE, screens 0)
- (root)/nodeRequire.ts (1 f, 16 l, FEATURE, screens 0)
- (root)/memoryDiagnostics.ts (1 f, 26 l, FEATURE, screens 0)
- process (10 f, 2254 l, FEATURE, screens 0)
- task-facts (5 f, 287 l, FEATURE, screens 0)
- remote-sync (1 f, 35 l, FEATURE, screens 0)
- storage (14 f, 1151 l, FEATURE, screens 0)
- startup-storage (4 f, 71 l, FEATURE, screens 0)
- (root)/symlinkPointsToTarget.ts (1 f, 34 l, FEATURE, screens 0)

### Layer 1
- runtime-tools (8 f, 1213 l, FEATURE, screens 0)
- task-groups (6 f, 542 l, FEATURE, screens 1 in 1 areas)
- broadcast (2 f, 319 l, FEATURE, screens 3 in 3 areas)
- client-config (2 f, 110 l, FEATURE, screens 0)
- client-scenes (2 f, 74 l, FEATURE, screens 2 in 2 areas)
- mcp-sync (2 f, 873 l, FEATURE, screens 8 in 4 areas)
- memory (4 f, 513 l, FEATURE, screens 1 in 1 areas)
- output-style (3 f, 317 l, FEATURE, screens 0)
- plugin-sync (4 f, 1549 l, FEATURE, screens 8 in 4 areas)
- prompt-attachment-transfer (2 f, 92 l, FEATURE, screens 0)
- source-server-management (1 f, 75 l, FEATURE, screens 5 in 3 areas)
- system (4 f, 1244 l, FEATURE, screens 2 in 2 areas)
- (root)/collection.ts (1 f, 48 l, FEATURE, screens 0)
- device (1 f, 212 l, FEATURE, screens 0)

### Layer 2
- logger (1 f, 65 l, FEATURE, screens 0)
- setting (6 f, 782 l, FEATURE, screens 1 in 1 areas)

### Layer 3
- providers (11 f, 1372 l, FEATURE, screens 0)
- credential (3 f, 305 l, ACCOUNT, screens 0)
- cua-permission-broker (11 f, 2027 l, FEATURE, screens 1 in 1 areas)
- official-mcp (2 f, 494 l, ACCOUNT, screens 0)
- plugin-ui-bridge (10 f, 789 l, FEATURE, screens 0)
- file (5 f, 1337 l, FEATURE, screens 12 in 11 areas)
- fileWatcher (2 f, 172 l, FEATURE, screens 2 in 2 areas)
- gen-ui (9 f, 380 l, FEATURE, screens 0)
- git (15 f, 4778 l, FEATURE, screens 3 in 2 areas)
- hooks (5 f, 679 l, FEATURE, screens 1 in 1 areas)
- onboarding (3 f, 487 l, FEATURE, screens 3 in 3 areas)
- subagents (7 f, 2023 l, FEATURE, screens 1 in 1 areas)
- terminal (5 f, 1339 l, FEATURE, screens 1 in 1 areas)
- data-root (5 f, 915 l, FEATURE, screens 0)

### Layer 4
- bigmodel (2 f, 330 l, BANNED, screens 0)
- marketing-touch (3 f, 214 l, FEATURE, screens 0)
- highspeed (4 f, 779 l, FEATURE, screens 0)
- media-preview (1 f, 94 l, FEATURE, screens 1 in 1 areas)

### Layer 5
- coding-plan-subscription (4 f, 1848 l, BANNED, screens 1 in 1 areas)
- cloud-content (3 f, 480 l, FEATURE, screens 0)

### Layer 6
- model-provider (29 f, 5355 l, FEATURE, screens 6 in 4 areas)

### Layer 7
- project-storage (14 f, 1363 l, FEATURE, screens 0, CIRCLE G19)
- session (46 f, 14450 l, FEATURE, screens 10 in 5 areas, CIRCLE G19)
- zcode-agent (37 f, 21997 l, FEATURE, screens 15 in 9 areas, CIRCLE G19)
- oauth (15 f, 3193 l, ACCOUNT, screens 0)
- orcarouter (7 f, 1267 l, FEATURE, screens 2 in 1 areas)

### Layer 8
- remote-projects (7 f, 746 l, FEATURE, screens 6 in 3 areas)
- project (6 f, 689 l, FEATURE, screens 7 in 4 areas)
- plugins (6 f, 508 l, FEATURE, screens 10 in 3 areas)
- zcode-session (5 f, 867 l, FEATURE, screens 9 in 6 areas)
- feedback (6 f, 1903 l, FEATURE, screens 3 in 2 areas)
- source-server-workspace (3 f, 349 l, FEATURE, screens 0)
- usage-stats (12 f, 3972 l, BANNED, screens 1 in 1 areas)
- window-controller (1 f, 84 l, FEATURE, screens 1 in 1 areas)
- conversation-telemetry (1 f, 28 l, FEATURE, screens 0)

### Layer 9
- bot-project-runtime (4 f, 226 l, FEATURE, screens 0)
- project-catalog (5 f, 88 l, FEATURE, screens 0)
- commands (3 f, 1197 l, FEATURE, screens 4 in 4 areas)
- conversation-share (11 f, 6520 l, FEATURE, screens 1 in 1 areas)
- skills (3 f, 1400 l, FEATURE, screens 6 in 5 areas)
- window-project-directory (4 f, 61 l, GLUE, screens 0)

### Layer 10
- bots (46 f, 20208 l, FEATURE, screens 2 in 2 areas)
- settings-sync (3 f, 2473 l, FEATURE, screens 5 in 2 areas)
- skill-sync (5 f, 940 l, FEATURE, screens 8 in 4 areas)
- project-workspace-navigation (4 f, 175 l, FEATURE, screens 0)

### Layer 11
- (root)/accessor.ts (1 f, 127 l, FEATURE, screens 0)
- (root)/node.ts (1 f, 3261 l, FEATURE, screens 0)

### Layer 12
- (root)/index.ts (1 f, 416 l, FEATURE, screens 0)

## What the services need from outside

Ledger files imported: PORTED 293, SKELETON 0, STAYS-JS 0 (by the content of the
Rust file; the ledger's status column reads todo on every row). Names per node: service-order.tsv.

Packages whose imported files stand in NO ledger row:
- packages/zcode-cua: imported by 3 nodes, 12 importing files (file counts added over imported packages)
- packages/shared: imported by 1 nodes, 2 importing files (file counts added over imported packages)
- packages/rpc: imported by 22 nodes, 46 importing files (file counts added over imported packages)

npm packages (each is work to replace by hand, or a lack):
- zod: 22 files; nodes: bigmodel bots conversation-share gen-ui marketing-touch model-provider project-storage project-workspace-navigation project remote-projects session task-groups usage-stats zcode-agent
- chokidar: 1 files; nodes: subagents
- yaml: 5 files; nodes: settings-sync skill-sync skills subagents terminal
- node-forge: 1 files; nodes: runtime-tools
- yazl: 1 files; nodes: feedback
- croner: 2 files; nodes: session
- @larksuiteoapi/node-sdk: 1 files; nodes: bots
- smol-toml: 3 files; nodes: providers settings-sync terminal
- yauzl: 1 files; nodes: cloud-content
- undici: 1 files; nodes: providers
- ignore: 1 files; nodes: file
- node-pty: 1 files; nodes: terminal
- vitest: 1 files; nodes: project-storage

Unresolved workspace specifiers:
- none

node builtins (importing files): net 2; http 3; url 1; buffer 4; string_decoder 1; sqlite 24; crypto 60; os 33; timers 4; module 3; util 5; path 104; zlib 2; https 1; fs 100; readline 2; tls 1; stream 3; child_process 18;

## Proposed rows (deliverable 3): proposed-rows-services.tsv

456 rows, 115104 lines. Every non-test file of packages/services/src that is in no
ledger row and is not banned by path. A file of a BANNED or ACCOUNT node keeps its row
with the kind beside it: the coordinator rules on it. 45 rows (25955 lines) have vendor
words in their text (column vendor_text_lines).

| svc_kind | rows | lines |
|---|---|---|
| GLUE | 4 | 61 |
| ACCOUNT | 16 | 3125 |
| FEATURE | 427 | 110724 |
| BANNED | 9 | 1194 |

Checks printed by order.c: rust_path collisions, paths the ledger already holds, and
whether the path convention reproduces the ledger rows of packages/services.

## For the coordinator's ruling

Three lists of rows of proposed-rows-services.tsv (they can overlap: vendor words are
counted by text, the kinds by the node):

| list | rows | lines | how to select |
|---|---|---|---|
| vendor words in the text | 45 | 25955 | vendor_text_lines > 0 |
| files of ACCOUNT nodes | 16 | 3125 | svc_kind = ACCOUNT |
| files of BANNED nodes not banned by path | 9 | 1194 | svc_kind = BANNED |

npm packages to replace, with the number of files that import each:

| package | importing files |
|---|---|
| zod | 22 |
| chokidar | 1 |
| yaml | 5 |
| node-forge | 1 |
| yazl | 1 |
| croner | 2 |
| @larksuiteoapi/node-sdk (banned vendor) | 1 |
| smol-toml | 3 |
| yauzl | 1 |
| undici | 1 |
| ignore | 1 |
| node-pty | 1 |
| vitest (test library, in one non-test file) | 1 |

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
