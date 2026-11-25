# Requests of lane f06

## lib.rs: optional crate-root re-exports (coordinator)

No dependency, manifest or build change is needed. lib.rs is not ours, so the convenience
re-exports below are requested; every other lane works without them (module paths):

```rust
pub use cell::{Attrs, Cell, Color, ColorDepth, Style};
pub use event::{Event, KeyCode, KeyEvent, Mods, MouseButton, MouseEvent, MouseKind, Reply};
pub use grid::Grid;
pub use term::{Terminal, TerminalOptions};
```
