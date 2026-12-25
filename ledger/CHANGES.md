# Changes of the port ledger made by hand

The ledger was generated once, by `ledger/tools/ledger.c`, as the closure of the command line
program's entry file. What that closure cannot see is added here by hand, each time with its reason
and its counts. (Rows added before this file existed are recorded in `guard/CHANGES.md`.)

## 2026-12-24: 416 files of `packages/services` join the ledger

Two measuring lanes showed (`lanes/t25/AREA-NEEDS.md`, `lanes/t25/SERVICES-PLAN.md`,
`lanes/t24/CENSUS.md`) that the screens of the original's graphical interface do not wait on any
unported file of the ledger. They wait on the original's services, which they call through an
accessor object across a process boundary, and of which the ledger held 7 files. In a one-process
terminal program a screen calls the service's implementation directly, so the implementations are
work to port.

Rows added: 416, with 104204 lines of the original, all for the crate `zc-services`. They are
the rows of kind FEATURE of `lanes/t25/proposed-rows-services.tsv`, without the directory
`conversation-share`. 31 of them (20039 lines) carry the flag `zai?`, as 23 older
rows do: the file holds branches for the vendor's own account or for services the owner banned; it
is ported without those branches, and its header names what was left out.

Not added, each for its reason:
- 16 rows that are account code by rule, and the 11 files of `conversation-share` (a hosted share
  service): whether account-tied features are kept is the owner's open decision.
- 9 files of directories that are banned as a whole: nothing that stays calls them.
- 4 files that only pass calls across the process boundary (61 lines): that boundary is gone.
- 23 files banned by their path have no row at all.

How the rows were made: ids and component numbers go on from the highest ones; every row is a
component of its own. That is a claim the tools did not prove: the directories `project-storage`,
`session` and `zcode-agent` import each other in a circle, which seems to rest on few files, and
whether single files import each other in a circle was not measured. The layer of a row is 82
plus its layer in `SERVICES-PLAN.md` (13 layers), so that it lies above everything the ledger
held before; the plan's layers are the order in which the directories can be ported. The Rust path
follows the convention of the 7 older rows. Each file got a one-line skeleton, and 69 new
module files lead to them.

No manifest and no lock changed: every ledger file these service files import belongs to
`zc-shared`, `zc-provider`, `zc-provider-node` or `zc-services` itself, which the crate
depends on already. The edge counts in the row of `zc-services` in `ledger/crates.tsv` still
describe the 7 older files; the counts for the whole package are in
`lanes/t25/service-external.tsv`. The npm packages that the service files use and that the port
must replace or leave out are listed in `SERVICES-PLAN.md`.

## 2026-12-24, later the same day: the components and layers of the 416 new rows, measured

The section above said that every new row counts as a component of its own, "which no tool
proved", and took a row's layer from the layer of its directory. A measuring lane then built the
import graph of the files themselves (`lanes/t25/files.c`, `lanes/t25/service-files.tsv`: 1,038
edges between the 423 files of the crate, each import resolved by name to the file that defines
it). Both claims were wrong, and the columns 6, 7 and 8 of the 416 rows now hold what the graph
demands (`lanes/t25/proposed-scc-layer.tsv`):

- Two rows are ONE component: `highspeed/highspeedCardService.ts` and
  `highspeed/highspeedHttpTransport.ts` import each other, the second by a type alone. With value
  imports only there is no circle in the package.
- The circle between the directories `project-storage`, `session` and `zcode-agent` is no circle
  between files: one import statement closes it at the level of directories.
- The files lie in 9 layers, not in the 13 of the directories; the layer was wrong on 376 rows.
  A row's layer is 82 plus its layer in the file graph, so the new rows span 82 to 90. 147 files
  (14,884 lines) import no other file of the package and can be ported first.

The 7 older rows of the crate keep the component numbers and layers that `ledger/tools/ledger.c`
gave them: other crates of the ledger import those files, and their layers must stay below the
layers of what imports them. Nothing outside the crate imports one of the 416.
