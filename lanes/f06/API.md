# zc-term kernel (lane f06): public API for lane f07 and the application

Coordinates and sizes are `u16`. Column `x` is 0 at the left, row `y` is 0 at the top. Nothing is
re-exported at the crate root (lib.rs is not ours): use the module paths, for example
`zc_term::cell::Style`, `zc_term::grid::Grid`, `zc_term::event::KeyEvent`.

## cell.rs

```rust
pub enum Color { Default, Indexed(u8), Rgb(u8, u8, u8) }           // Copy, Eq, Hash, Default = Default
impl Color { const fn rgb(r, g, b); const fn from_hex(u32 /* 0xRRGGBB */);
             fn to_rgb(self) -> Option<(u8, u8, u8)>;               // None for Default; xterm palette for Indexed
             fn downgrade(self, ColorDepth) -> Color }
pub enum ColorDepth { Ansi16, Ansi256, TrueColor }                  // ColorDepth::detect(), from_env_values(..)

pub struct Attrs(u8);   // consts NONE BOLD DIM ITALIC UNDERLINE REVERSE STRIKE ALL;  | & ! |=
impl Attrs { fn contains(self, Attrs) -> bool; fn union(self, Attrs); fn without(self, Attrs);
             fn insert(&mut self, Attrs); fn remove(&mut self, Attrs); fn is_empty(self); fn bits(self) -> u8 }

pub struct Style { pub fg: Color, pub bg: Color, pub attrs: Attrs }  // Copy, Eq, Hash, Default
impl Style { const DEFAULT; const fn new();
             const fn fg(self, Color) / bg(self, Color) / with_attrs(self, Attrs) / without_attrs(self, Attrs);
             const fn bold / dim / italic / underline / reverse / strike (self) -> Style;
             fn patch(self, over: Style) -> Style;    // over's non-Default colours win, attrs are united
             fn is_default(&self) -> bool }

pub struct CompactStr;  // inline up to 8 bytes, else boxed; Deref<Target = str>; new(&str), as_str()
pub struct Cell { pub text: CompactStr, pub width: u8, pub style: Style }   // Clone, Eq
// width: 1 or 2 in the cell that holds a cluster; 0 in the continuation cell right after a wide one
impl Cell { fn blank(Style) -> Cell; fn continuation(Style) -> Cell;
            fn new(text: &str, Style) -> Cell;    // first cluster only; control / zero-width input => blank
            fn text(&self) -> &str; fn is_blank(&self) -> bool; fn is_wide(&self) -> bool;
            fn is_continuation(&self) -> bool }
```

## grid.rs

```rust
pub struct Grid;   // Clone, Eq, Debug
impl Grid {
    fn new(cols: u16, rows: u16) -> Grid;      fn cols(&self) -> u16;   fn rows(&self) -> u16;   fn size(&self) -> (u16, u16);
    fn resize(&mut self, cols: u16, rows: u16);                 // keeps the overlap, blanks the rest
    fn cell(&self, x: u16, y: u16) -> Option<&Cell>;            fn row(&self, y: u16) -> &[Cell];
    fn row_text(&self, y: u16) -> String;  fn text_lines(&self) -> Vec<String>;   // for tests and golden files
    fn put(&mut self, x: u16, y: u16, text: &str, style: Style) -> usize;
        // one cluster per cell run, wide = pair, clipped at the grid edge; control characters
        // (\t \n ESC) and zero-width clusters are skipped (expand tabs before painting);
        // returns the columns written
    fn put_in(&mut self, x: i32, y: i32, text: &str, style: Style, min_x: u16, max_x: u16) -> usize;
        // same, clipped to the columns min_x..max_x; x may be negative (text scrolled off to the left);
        // a wide cluster that would cross a clip edge is not written
    fn fill(&mut self, x: u16, y: u16, w: u16, h: u16, style: Style);                      // blanks with that style
    fn fill_with(&mut self, x: u16, y: u16, w: u16, h: u16, text: &str, style: Style);
    fn patch_style(&mut self, x: u16, y: u16, w: u16, h: u16, style: Style);               // Style::patch over a rectangle
    fn clear(&mut self);                                      // blanks everything and hides the cursor
    fn set_cursor(&mut self, Option<(u16, u16)>);  fn cursor(&self) -> Option<(u16, u16)>; // text cursor shown after the frame
}
```
Overwriting half of a wide cluster blanks the other half. All clipping and pairing lives in `Grid`.

## event.rs

```rust
pub enum Event { Key(KeyEvent), Mouse(MouseEvent), Paste(String), Resize(u16, u16), Focus(bool), Reply(Reply) }
pub struct KeyEvent { pub code: KeyCode, pub mods: Mods }       // Copy; KeyEvent::new / plain / ctrl(c) / alt(c); fn text(&self) -> Option<char>
pub enum KeyCode { Char(char), Enter, Tab, BackTab, Backspace, Delete, Insert, Esc, Up, Down, Left, Right,
                   Home, End, PageUp, PageDown, F(u8) }
pub struct Mods(u8);   // consts NONE SHIFT ALT CTRL SUPER; | & ; contains intersects union without is_empty
pub struct MouseEvent { pub kind: MouseKind, pub x: u16, pub y: u16, pub mods: Mods }
pub enum MouseKind { Down(MouseButton), Up(MouseButton), Drag(MouseButton), Move,
                     ScrollUp, ScrollDown, ScrollLeft, ScrollRight }
pub enum MouseButton { Left, Middle, Right }
pub enum Reply { CursorPosition { x: u16, y: u16 }, Background(u8, u8, u8), Foreground(u8, u8, u8),
                 KittyKeyboard(u32), DeviceAttributes }
```
Key normalisation (identical for the legacy and the kitty encoding): Ctrl+letter is `Char('a')` + CTRL;
Shift+letter is the upper-case char with NO `SHIFT` bit; Shift+Tab is `BackTab` with no SHIFT bit;
`0x0a` (Ctrl+J) is `Char('j')` + CTRL; `0x0d` is `Enter`; `0x7f` and `0x08` are `Backspace`; an ESC prefix
adds `ALT`; Shift+Enter is `Enter` + SHIFT (kitty protocol terminals only). Key releases are dropped,
repeats are reported as presses. Mouse coordinates are zero-based cells. Paste text has `\r\n` and `\r`
turned into `\n`. There is no press/release kind on `KeyEvent` (contract: exactly `code` and `mods`).

## width.rs

`grapheme_width(&str) -> usize` (0, 1 or 2; rules in the module doc), `str_width(&str) -> usize`,
`graphemes(&str) -> Graphemes` (double-ended), `grapheme_indices(&str)`, `grapheme_cells(&str)` (cluster,
width), `split_at_width(&str, cols) -> (head, rest, head_width)`, `truncate_to_width(&str, cols) ->
(&str, usize)`, `floor_grapheme_boundary(&str, byte_index)`, `is_unprintable(&str)`, `MAX_GRAPHEME_WIDTH`.
Control characters (including `\t`) have width 0.

## diff.rs

`diff(prev: &Grid, next: &Grid, out: &mut Vec<u8>)`, `full(next: &Grid, out: &mut Vec<u8>)`, and
`diff_with` / `full_with` taking `&DiffOptions { color: ColorDepth }`. Different sizes mean a full repaint.
The output assumes a default SGR pen and unknown cursor position at the start and leaves the pen default.

## input.rs

`Decoder::{new(), feed(&[u8]) -> Vec<Event>, flush() -> Vec<Event>, has_pending() -> bool,
expect_cursor_report(bool)}`, `ESCAPE_TIMEOUT` (30 ms). Feed any chunking; call `flush()` after
`ESCAPE_TIMEOUT` without input while `has_pending()`.

## raw.rs, size.rs

`RawMode::{enter(fd), enter_split(in_fd, out_fd), set_alt_screen(bool), set_cursor_visible(bool),
set_mouse(MouseMode), set_bracketed_paste(bool), set_focus_events(bool), set_kitty_keyboard(bool),
set_sync_output(bool), write(&[u8]), restore()}` (restores on drop and from a panic hook),
`MouseMode { Off, Click, Drag, Motion }`, `raw::seq::*` byte constants, `write_all_fd`, `read_fd`.
`size::terminal_size(fd) -> (cols, rows)` (falls back to `COLUMNS` / `LINES`, then 80 x 24),
`size::try_terminal_size(fd) -> io::Result<(u16, u16)>`.

## term.rs

```rust
Terminal::open() -> io::Result<Terminal>                       // /dev/tty, else stdin + stdout when both are ttys
Terminal::open_with(&TerminalOptions) / open_fds(in_fd, out_fd, &TerminalOptions)
Terminal::draw(&mut self, impl FnOnce(&mut Grid))              // clears the back grid first: paint the whole frame
Terminal::flush(&mut self) -> io::Result<()>                   // one write(), wrapped in 2026; silent when nothing changed
Terminal::poll_event(&mut self, impl Into<Option<Duration>>) -> io::Result<Option<Event>>   // Ok(None) on timeout
Terminal::size() -> (u16, u16);   invalidate();   raw_mut() -> &mut RawMode;   color_depth();   owns_tty()
Terminal::request_background / request_foreground / request_cursor_position / request_kitty_keyboard /
          request_device_attributes   // queries: answers come back as Event::Reply(..)
Terminal::copy_to_clipboard(&str)      // OSC 52
```
`TerminalOptions { alt_screen, mouse, bracketed_paste, focus_events, kitty_keyboard, sync_output, color }`
(all on by default, mouse = Motion, color = detected). One `Terminal` per process at a time is the design:
`zc_rt::signal` allows 8 subscribers per signal.
