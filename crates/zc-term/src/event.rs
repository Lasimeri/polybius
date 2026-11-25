//! Input events: keys, mouse, paste, resize, focus and terminal replies.
//!
//! [`crate::input::Decoder`] produces everything here except [`Event::Resize`], which the
//! terminal raises from the SIGWINCH pipe. Key events carry no press/release kind: key releases
//! reported by the kitty keyboard protocol are dropped by the decoder and repeats are reported
//! as presses.

use std::ops::{BitAnd, BitOr, BitOrAssign};

/// Keyboard modifiers as a bit set.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Mods(u8);

impl Mods {
    /// No modifier.
    pub const NONE: Mods = Mods(0);
    /// Shift.
    pub const SHIFT: Mods = Mods(1);
    /// Alt (also Meta and Option, and the ESC prefix of legacy terminals).
    pub const ALT: Mods = Mods(1 << 1);
    /// Control.
    pub const CTRL: Mods = Mods(1 << 2);
    /// Super (Windows or Command key); only the kitty keyboard protocol reports it.
    pub const SUPER: Mods = Mods(1 << 3);

    /// The raw bits (bit 0 shift, 1 alt, 2 ctrl, 3 super).
    pub const fn bits(self) -> u8 {
        self.0
    }

    /// True when no modifier is set.
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// True when every modifier of `other` is set.
    pub const fn contains(self, other: Mods) -> bool {
        self.0 & other.0 == other.0
    }

    /// True when any modifier of `other` is set.
    pub const fn intersects(self, other: Mods) -> bool {
        self.0 & other.0 != 0
    }

    /// The union of both sets.
    pub const fn union(self, other: Mods) -> Mods {
        Mods(self.0 | other.0)
    }

    /// This set without the modifiers of `other`.
    pub const fn without(self, other: Mods) -> Mods {
        Mods(self.0 & !other.0)
    }

    /// Decodes the modifier parameter of a CSI sequence (`1 + bits`, bits: shift 1, alt 2,
    /// ctrl 4, super 8, hyper 16, meta 32, caps lock 64, num lock 128). Meta counts as alt;
    /// hyper and the lock states are dropped. A value of 0 or 1 means no modifier.
    pub const fn from_csi_param(param: u32) -> Mods {
        let bits = param.saturating_sub(1);
        let mut mods = 0u8;
        if bits & 1 != 0 {
            mods |= Mods::SHIFT.0;
        }
        if bits & (2 | 32) != 0 {
            mods |= Mods::ALT.0;
        }
        if bits & 4 != 0 {
            mods |= Mods::CTRL.0;
        }
        if bits & 8 != 0 {
            mods |= Mods::SUPER.0;
        }
        Mods(mods)
    }
}

impl BitOr for Mods {
    type Output = Mods;
    fn bitor(self, rhs: Mods) -> Mods {
        self.union(rhs)
    }
}

impl BitOrAssign for Mods {
    fn bitor_assign(&mut self, rhs: Mods) {
        self.0 |= rhs.0;
    }
}

impl BitAnd for Mods {
    type Output = Mods;
    fn bitand(self, rhs: Mods) -> Mods {
        Mods(self.0 & rhs.0)
    }
}

/// The key of a [`KeyEvent`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum KeyCode {
    /// A character key. Letters typed with shift arrive upper case (and without the `SHIFT`
    /// modifier); a control character arrives as the letter with `CTRL` (`0x01` is `'a'` + CTRL).
    Char(char),
    /// Enter or Return.
    Enter,
    /// Tab.
    Tab,
    /// Shift+Tab (the `SHIFT` modifier is folded into the code).
    BackTab,
    /// Backspace.
    Backspace,
    /// Delete (forward delete).
    Delete,
    /// Insert.
    Insert,
    /// Escape.
    Esc,
    /// Cursor up.
    Up,
    /// Cursor down.
    Down,
    /// Cursor left.
    Left,
    /// Cursor right.
    Right,
    /// Home.
    Home,
    /// End.
    End,
    /// Page up.
    PageUp,
    /// Page down.
    PageDown,
    /// A function key, `F(1)` to `F(35)`.
    F(u8),
}

/// A key press.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct KeyEvent {
    /// The key.
    pub code: KeyCode,
    /// The modifiers held.
    pub mods: Mods,
}

impl KeyEvent {
    /// A key with modifiers.
    pub const fn new(code: KeyCode, mods: Mods) -> KeyEvent {
        KeyEvent { code, mods }
    }

    /// A key without modifiers.
    pub const fn plain(code: KeyCode) -> KeyEvent {
        KeyEvent {
            code,
            mods: Mods::NONE,
        }
    }

    /// The character key `c` with Ctrl held.
    pub const fn ctrl(c: char) -> KeyEvent {
        KeyEvent {
            code: KeyCode::Char(c),
            mods: Mods::CTRL,
        }
    }

    /// The character key `c` with Alt held.
    pub const fn alt(c: char) -> KeyEvent {
        KeyEvent {
            code: KeyCode::Char(c),
            mods: Mods::ALT,
        }
    }

    /// The character this key types, when it is a plain text key: a character without Ctrl,
    /// Alt or Super held.
    pub fn text(&self) -> Option<char> {
        match self.code {
            KeyCode::Char(c) if !self.mods.intersects(Mods::CTRL | Mods::ALT | Mods::SUPER) => {
                Some(c)
            }
            _ => None,
        }
    }
}

/// A mouse button.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MouseButton {
    /// The primary button.
    Left,
    /// The wheel button.
    Middle,
    /// The secondary button.
    Right,
}

/// What a mouse report says happened.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MouseKind {
    /// A button went down.
    Down(MouseButton),
    /// A button was released.
    Up(MouseButton),
    /// The pointer moved with a button held.
    Drag(MouseButton),
    /// The pointer moved with no button held (needs mouse mode 1003).
    Move,
    /// The wheel turned away from the user.
    ScrollUp,
    /// The wheel turned toward the user.
    ScrollDown,
    /// Horizontal wheel to the left.
    ScrollLeft,
    /// Horizontal wheel to the right.
    ScrollRight,
}

/// A mouse report with zero-based cell coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MouseEvent {
    /// What happened.
    pub kind: MouseKind,
    /// Column, 0 at the left edge.
    pub x: u16,
    /// Row, 0 at the top edge.
    pub y: u16,
    /// Modifiers held.
    pub mods: Mods,
}

/// An answer from the terminal to a query the program sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Reply {
    /// Cursor position report (`CSI row ; col R`), converted to zero-based `(x, y)`.
    CursorPosition {
        /// Column, 0 at the left edge.
        x: u16,
        /// Row, 0 at the top edge.
        y: u16,
    },
    /// Answer to the OSC 11 query: the terminal's background colour, 8 bits per channel.
    Background(u8, u8, u8),
    /// Answer to the OSC 10 query: the terminal's foreground colour, 8 bits per channel.
    Foreground(u8, u8, u8),
    /// Answer to the kitty keyboard query (`CSI ? flags u`): the flags currently active. Its
    /// arrival proves that the terminal speaks the protocol.
    KittyKeyboard(u32),
    /// Primary device attributes (`CSI ? ... c`). Every terminal answers this query, and it
    /// answers after the queries sent before it, so it marks the end of a probe batch.
    DeviceAttributes,
}

/// Everything the program can be woken for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// A key press.
    Key(KeyEvent),
    /// A mouse report.
    Mouse(MouseEvent),
    /// Text pasted through bracketed paste mode, line breaks normalised to `\n`.
    Paste(String),
    /// The terminal was resized to `(cols, rows)`.
    Resize(u16, u16),
    /// The terminal window gained (`true`) or lost (`false`) focus.
    Focus(bool),
    /// A reply to a query.
    Reply(Reply),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mods_algebra() {
        let m = Mods::CTRL | Mods::SHIFT;
        assert!(m.contains(Mods::CTRL));
        assert!(m.contains(Mods::CTRL | Mods::SHIFT));
        assert!(!m.contains(Mods::ALT));
        assert!(m.intersects(Mods::ALT | Mods::SHIFT));
        assert!(!m.intersects(Mods::ALT | Mods::SUPER));
        assert_eq!(m.without(Mods::SHIFT), Mods::CTRL);
        assert!(Mods::NONE.is_empty());
        assert!(!m.is_empty());
        assert_eq!(m & Mods::CTRL, Mods::CTRL);
        let mut n = Mods::NONE;
        n |= Mods::SUPER;
        assert_eq!(n.bits(), 8);
        assert_eq!(Mods::SHIFT.bits(), 1);
    }

    #[test]
    fn csi_modifier_parameter() {
        assert_eq!(Mods::from_csi_param(0), Mods::NONE);
        assert_eq!(Mods::from_csi_param(1), Mods::NONE);
        assert_eq!(Mods::from_csi_param(2), Mods::SHIFT);
        assert_eq!(Mods::from_csi_param(3), Mods::ALT);
        assert_eq!(Mods::from_csi_param(5), Mods::CTRL);
        assert_eq!(Mods::from_csi_param(6), Mods::CTRL | Mods::SHIFT);
        assert_eq!(Mods::from_csi_param(9), Mods::SUPER);
        // Meta counts as alt; hyper, caps lock and num lock are dropped.
        assert_eq!(Mods::from_csi_param(1 + 32), Mods::ALT);
        assert_eq!(Mods::from_csi_param(1 + 16), Mods::NONE);
        assert_eq!(Mods::from_csi_param(1 + 64 + 128 + 4), Mods::CTRL);
    }

    #[test]
    fn key_event_helpers() {
        assert_eq!(KeyEvent::plain(KeyCode::Enter).mods, Mods::NONE);
        assert_eq!(
            KeyEvent::ctrl('c'),
            KeyEvent::new(KeyCode::Char('c'), Mods::CTRL)
        );
        assert_eq!(KeyEvent::alt('x').mods, Mods::ALT);
        assert_eq!(KeyEvent::plain(KeyCode::Char('q')).text(), Some('q'));
        assert_eq!(
            KeyEvent::new(KeyCode::Char('Q'), Mods::SHIFT).text(),
            Some('Q')
        );
        assert_eq!(KeyEvent::ctrl('c').text(), None);
        assert_eq!(KeyEvent::alt('x').text(), None);
        assert_eq!(KeyEvent::plain(KeyCode::Up).text(), None);
    }

    #[test]
    fn events_compare_and_clone() {
        let a = Event::Paste("x".to_string());
        assert_eq!(a.clone(), a);
        assert_ne!(Event::Focus(true), Event::Focus(false));
        let reply = Event::Reply(Reply::Background(1, 2, 3));
        assert_eq!(reply, Event::Reply(Reply::Background(1, 2, 3)));
        let mouse = MouseEvent {
            kind: MouseKind::Move,
            x: 1,
            y: 2,
            mods: Mods::NONE,
        };
        assert_eq!(Event::Mouse(mouse), Event::Mouse(mouse));
    }
}
