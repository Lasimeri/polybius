# Files ported since the audit's commit 26c197d, by names

Files ported since the audit: 6 (793 lines of the original, 2865 lines of Rust). By names: BY-NAMES-WHOLE 3, TYPES-ONLY 2, GAPS 1, MOVED 0; HEADER-OPEN (beside another class) 2.
Names found nowhere: 1; after one read each: NOT PORTED 0, RENAMED 0, FOLDED 1, NOT NEEDED IN ONE PROCESS 0, HEADER SAYS SO 0, not judged 0.

## NOT PORTED, with the lane that owns the file

None.

## The files

State of the working tree at commit baf8934; the coordinator's list was made at 5533507. A name found proves no body; a type is counted and not looked up.

| id | original | lines | Rust lines | values | types | nowhere | classes |
|---|---|---|---|---|---|---|---|
| 2229 | packages/rpc/src/foundation.ts | 260 | 1314 | 8 | 3 | 1 | GAPS+HEADER-OPEN |
| 1812 | packages/services/src/descriptors.ts | 16 | 126 | 1 | 1 | 0 | BY-NAMES-WHOLE+HEADER-OPEN |
| 1822 | packages/services/src/process/processTreeTypes.ts | 72 | 169 | 0 | 10 | 0 | TYPES-ONLY |
| 2028 | packages/services/src/project-storage/contract.ts | 112 | 391 | 1 | 11 | 0 | BY-NAMES-WHOLE |
| 1961 | packages/services/src/providers/api/apiJson.ts | 92 | 308 | 1 | 0 | 0 | BY-NAMES-WHOLE |
| 2108 | packages/services/src/zcode-agent/zcodeAgentPluginParams.ts | 241 | 557 | 0 | 35 | 0 | TYPES-ONLY |

## The names found nowhere

| original | name | verdict | Rust place | rests on | why |
|---|---|---|---|---|---|
| packages/rpc/src/foundation.ts | CancellationToken | FOLDED | crates/zc-rpc/src/foundation.rs l.546 struct CancellationToken, l.553 fn none | read: Rust lines 543-582; original lines 220-254 | the original has an interface and a namespace of one name (l.223, l.228) whose only value is None; Rust has one struct and None is its associated fn none; the tool does not let a struct serve a namespace (it counts the case in nowhere_but_other_kind_in_file) |

## Made by

- `tcc -Wall -Werror -run lanes/t24/tools/audit.c ORIGINAL ledger/port.tsv . lanes/t24/rerun-r11 baf8934 lanes/t24/tools/audit-verdicts.tsv CRATE` for CRATE = zc-rpc and zc-services (writes rerun-r11/work/audit-CRATE.tsv).
- `awk -v tsv=.. -v md=.. -v commit=baf8934 -f lanes/t24/tools/since11.awk coordinator-tools/ported-since-26c197d.tsv lanes/t24/tools/ported-verdicts.tsv lanes/t24/rerun-r11/work/audit-zc-rpc.tsv lanes/t24/rerun-r11/work/audit-zc-services.tsv`.
