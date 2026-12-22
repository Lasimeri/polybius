# The C core of XKS-Memory

These files are the core library of XKS-Memory (github.com/Lasimeri/XKS-Memory, MIT, see LICENSE),
copied unchanged from its commit 68b3e11 (version 1.0.0 plus one commit, store schema 5): the
library target `xksm` of its `CMakeLists.txt`, that is `include/xksm.h` and every `.c` and `.h`
file under `src/` except `src/storage/schema.c` (the SQLite migrations, which the 1.0.0 library no
longer compiles). Since 1.0.0 the core keeps its store in a directory of its own format
("artichoke", `src/artichoke/`) and needs no SQLite. The optional OpenCL backend, the llama
embedding tool, the SQLite migration tool (`artichoke port`), the command line tool and the
terminal interface of that project are not part of this copy.

They were brought in with

    git -C XKS-Memory ls-tree -r --name-only 68b3e11 src include | grep -v '^src/storage/schema.c$' \
        | xargs git -C XKS-Memory archive 68b3e11 | tar -x -C crates/xksm/c

Two files are not from XKS-Memory:

- `layout.c` reports structure sizes and field offsets to the Rust tests of this crate, so that
  a binding that drifts from `xksm.h` fails a test (generated with `src/layout.rs` from one list).
- `glue.c` gives the Rust harness the few internal calls of the project's `cli/harness.c` it needs
  (the store directory, a memory's vector, the recall without snippets, the record cache context,
  the rebuild probe, the telemetry of a recall, the budget estimate, the excerpt compression).

To update: copy the same set of files from a newer commit, change the commit named here, compare
the `add_library(xksm ...)` list with `build.rs`, and run the tests of this crate (the test
against the command line tool compares the results with the installed `xksm`).
