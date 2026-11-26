# The C core of XKS-Memory

These files are the core library of XKS-Memory (github.com/Lasimeri/XKS-Memory, MIT, see LICENSE),
copied unchanged from its commit 2777ba2 (version 0.2.0): `include/xksm.h` and every `.c` and `.h`
file of `src/`. The optional CUDA, Knights Corner and OpenCL backends, the command line tool and
the terminal interface of that project are not part of this copy.

`layout.c` is not from XKS-Memory: it reports structure sizes and field offsets to the Rust
tests of this crate, so that a binding that drifts from `xksm.h` fails a test.

To update: copy the same set of files from a newer commit, change the commit named here, and run
the tests of this crate.
