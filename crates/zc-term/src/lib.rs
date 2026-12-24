//! Hand-written terminal engine for the ZCodium Rust port.
//!
//! Built on std and libc only: raw mode through termios, an in-memory cell grid, a diffed
//! flush of ANSI escape sequences, a decoder for keys, mouse reports and pasted text, and an
//! immediate-mode layout with a small widget set. No terminal-UI or terminal-backend crate is
//! used, here or anywhere in the workspace. The public contract is in docs/FOUNDATIONS.md
//! (lanes f06 and f07).

pub mod cell;
pub mod code_spans;
pub mod diff;
pub mod event;
pub mod grid;
pub mod input;
pub mod layout;
pub mod markdown;
pub mod markdown_spans;
pub mod node;
pub mod paint;
pub mod raw;
pub mod size;
pub mod term;
pub mod theme;
pub mod widgets;
pub mod width;
pub mod wrap;

// Re-exports requested by lane f06 (lanes/f06/REQUESTS.md).
pub use cell::{Attrs, Cell, Color, ColorDepth, Style};
pub use event::{Event, KeyCode, KeyEvent, Mods, MouseButton, MouseEvent, MouseKind, Reply};
pub use grid::Grid;
pub use term::{Terminal, TerminalOptions};
