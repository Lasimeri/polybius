# The logic of the graphical interface, file by file (lane t25, run 5)

Every number below is written by lanes/t25/logic-plan.awk from logic-files.tsv (logic.c),
logic-graph-nodes.tsv and logic-graph-outside.tsv (logic-graph.c), gui.tsv and the ledger.
The command lines are at the head of each tool. Every KIND is ASSIGNED BY RULE.

## The rule and its check

First match, on tokens of code (comments and strings out). page = uses of document, window,
navigator, localStorage, sessionStorage, indexedDB, observers, requestAnimationFrame, DOM
event listeners; talk = fetch, WebSocket, EventSource, ipcRenderer, the preload bridge, value
imports of @zcode/rpc or @zcode/client.

1. BROWSER-BOUND: page >= 10, or page >= 2 and 100*page >= 3*lines.
2. TRANSPORT: talk >= 5, or talk >= 1 and 100*talk >= 2*lines.
3. STATE-HOOK: a call of a React hook, or a use<Name> definition in a file that calls use<Name>.
4. PURE: page 0, talk 0, no value import of react or electron.
5. UNCLEAR: the rest.

Checked by one Read of the first 100 lines, every (N/8)th file by path (logic-judged.tsv,
the lane's judgment): wrong PURE 0 of 8, STATE-HOOK 1 of 8, BROWSER-BOUND 2 of 8, TRANSPORT
0 of 4 (all); of 8 UNCLEAR files a reader can decide 5. Not repaired. Known misses: DOM element
APIs are not counted (column element_apis of logic-files.tsv says where they are); a document
handed in as a parameter; window uses that are only end-to-end test hooks.

## (a) Files and lines by package and kind

| package | PURE | STATE-HOOK | TRANSPORT | UNCLEAR | BROWSER-BOUND | all |
|---|---|---|---|---|---|---|
| ui | 541 / 78973 | 202 / 34694 | 1 / 112 | 48 / 8606 | 28 / 3430 | 820 / 125815 |
| desktop | 39 / 7156 | 0 / 0 | 1 / 423 | 7 / 3915 | 0 / 0 | 47 / 11494 |
| server | 44 / 10487 | 0 / 0 | 0 / 0 | 6 / 1771 | 0 / 0 | 50 / 12258 |
| client | 1 / 16 | 0 / 0 | 2 / 133 | 2 / 386 | 0 / 0 | 5 / 535 |
| zcode-server-cli | 36 / 5303 | 0 / 0 | 0 / 0 | 3 / 605 | 0 / 0 | 39 / 5908 |
| all | 661 / 101935 | 202 / 34694 | 4 / 668 | 66 / 15283 | 28 / 3430 | 961 / 156010 |

(each cell is files / lines)

## (b) File layers

Layer 0 imports no other LOGIC file. Ledger layer of a proposed row = file layer + 91.
The layers count edges between LOGIC files only; what a file needs from screens, services and
files in no row is not in them (logic-graph-outside.tsv).

| layer | files | lines | of them PURE files | PURE lines | files with a proposed row | their lines |
|---|---|---|---|---|---|---|
| 0 | 385 | 36793 | 312 | 28605 | 339 | 30732 |
| 1 | 188 | 33878 | 121 | 22785 | 163 | 28685 |
| 2 | 103 | 20328 | 71 | 15791 | 94 | 18496 |
| 3 | 56 | 12596 | 41 | 8445 | 53 | 10937 |
| 4 | 43 | 10394 | 35 | 9390 | 41 | 10085 |
| 5 | 38 | 6846 | 29 | 5638 | 35 | 6455 |
| 6 | 46 | 10907 | 21 | 4587 | 42 | 8448 |
| 7 | 23 | 5600 | 13 | 1851 | 22 | 5157 |
| 8 | 45 | 10544 | 6 | 3115 | 44 | 10178 |
| 9 | 25 | 6545 | 8 | 1031 | 25 | 6545 |
| 10 | 7 | 1386 | 3 | 651 | 7 | 1386 |
| 11 | 2 | 193 | 1 | 46 | 2 | 193 |

## (c) The npm packages of the PURE and STATE-HOOK files

Files that name the package in an import; `value` = not only as types. Node builtins after.

| npm | files | value | of them PURE |
|---|---|---|---|
| react | 197 | 189 | 8 |
| zustand | 23 | 23 | 20 |
| @pierre/diffs | 5 | 3 | 5 |
| lexical | 5 | 5 | 4 |
| lucide-react | 4 | 4 | 4 |
| shiki | 4 | 0 | 4 |
| zod | 4 | 4 | 3 |
| @tanstack/react-virtual | 3 | 0 | 2 |
| @dnd-kit/core | 2 | 1 | 1 |
| unified | 2 | 0 | 2 |
| @dnd-kit/sortable | 1 | 0 | 1 |
| @lexical/react | 1 | 1 | 0 |
| @xterm/xterm | 1 | 0 | 1 |
| clsx | 1 | 1 | 1 |
| nanoid | 1 | 1 | 1 |
| pinyin-pro | 1 | 1 | 1 |
| radix-ui | 1 | 1 | 0 |
| react-dom | 1 | 1 | 0 |
| ssh2 | 1 | 0 | 1 |
| swr | 1 | 1 | 0 |
| tailwind-merge | 1 | 1 | 1 |
| tailwindcss | 1 | 1 | 1 |
| yauzl | 1 | 1 | 1 |

| builtin | files | value | of them PURE |
|---|---|---|---|
| node:path | 38 | 38 | 38 |
| node:fs | 37 | 37 | 37 |
| node:crypto | 21 | 21 | 21 |
| node:os | 13 | 13 | 13 |
| node:child_process | 9 | 9 | 9 |
| node:stream | 8 | 5 | 8 |
| node:net | 5 | 5 | 5 |
| node:http | 2 | 1 | 2 |
| node:url | 2 | 2 | 2 |
| node:util | 2 | 2 | 2 |
| node:worker_threads | 2 | 2 | 2 |
| node:async_hooks | 1 | 1 | 1 |
| node:events | 1 | 1 | 1 |
| node:process | 1 | 1 | 1 |
| node:readline | 1 | 1 | 1 |
| node:string_decoder | 1 | 1 | 1 |
| node:timers | 1 | 1 | 1 |
| node:zlib | 1 | 1 | 1 |

## (d) Proposed rows: proposed-rows-logic.tsv

Rows 867 (137297 lines): PURE, STATE-HOOK, TRANSPORT. The 13 ledger columns, then kind, area,
browser_uses. id, flags, wave, lane are empty; rust_path is `?`. THE CRATE IS A QUESTION for the
coordinator, proposed by package: ?ui, ?desktop, ?server, ?client, ?server-cli. Components are
numbered from 2100 on, layers from 91 on (the ledger's highest: component 2099, layer 90).

Self-checks: id columns filled 0; ts_path already in the ledger 0; rows without 13
fields before the added ones 0; components with a member that has no row 0; kinds that
differ between logic-files.tsv and the graph 0.

## Files with no row, listed apart (logic-norow.tsv)

BROWSER-BOUND 28 files, 3430 lines. UNCLEAR 66 files, 15283 lines. Together 94 files, 18713 lines.
UNCLEAR is not "do not port": it waits for a ruling.

## For the coordinator's ruling

1. The crate of each package (the column holds a question).
2. UNCLEAR files: row, or not (of the 8 read, 2 are transport, 2 browser-bound, 1 pure).
3. Vendor or account branches: files of gui.tsv marked mark:branches, by kind (files / lines):
   PURE 21 / 4587; STATE-HOOK 8 / 1709; TRANSPORT 0 / 0; UNCLEAR 1 / 409; BROWSER-BOUND 0 / 0;
   A row ports the file and leaves these branches out. Account code whose path holds no vendor
   or account word is inside LOGIC unmarked (GUI-CATALOGUE.md section 10), e.g. the OAuth token
   refresh hook packages/ui/src/hooks/useTokenRefresh.ts.
4. TRANSPORT of a REMOTE server (packages/desktop/src/host/serverRemoteConnection.ts) stays a
   network client in one process.
5. SCREEN files that the logic imports most are providers and hooks in .tsx files
   (logic-graph-screens.tsv: useServices, toast, TabStoreProvider, usePlatform).
6. Targets in no ledger row are mostly packages/rpc and packages/zcode-cua files
   (logic-graph-outside.tsv, where = no-row).
