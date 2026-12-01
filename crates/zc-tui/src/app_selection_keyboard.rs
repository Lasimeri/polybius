//! Port of `apps/zcode-cli/packages/tui/src/app-selection-keyboard.ts`, the two helpers the
//! question panel needs: [`clamp_index`] and [`printable_key`], with [`TuiKeyEvent`], the fields
//! of opentui's `KeyEvent` the TUI's key handlers read.
//!
//! Not ported yet: the selection screen itself (`filterSelectionItems`,
//! `visibleSelectionItemWindow`, `handleSelectionKey`, `selectionInputDisplayValue`): the chat
//! screen has no selection panel (lanes/t3/STATUS.md).

/// A key as opentui reports it (`KeyEvent`): its name (`"return"`, `"escape"`, `"up"`,
/// `"space"`, `"a"`, `"1"`, ...), the modifiers, and the text it typed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TuiKeyEvent {
    /// The key's name (letters in lower case; Shift is in `shift`).
    pub name: String,
    /// Ctrl was held.
    pub ctrl: bool,
    /// Meta (Alt) was held.
    pub meta: bool,
    /// Shift was held.
    pub shift: bool,
    /// The text the key produced.
    pub sequence: String,
}

impl TuiKeyEvent {
    /// A key with only a name (`return`, `up`, ...), no modifiers and no text.
    pub fn named(name: &str) -> TuiKeyEvent {
        TuiKeyEvent {
            name: name.to_string(),
            ..TuiKeyEvent::default()
        }
    }
}

/// `index` kept inside `0..length` (0 for an empty list).
pub fn clamp_index(index: i64, length: usize) -> usize {
    if length == 0 {
        return 0;
    }
    index.clamp(0, length as i64 - 1) as usize
}

/// The character a key types, if it types one: none with Ctrl or Meta; a space for `space`; a
/// one-character name (upper case with Shift); else a one-character sequence.
pub fn printable_key(key: &TuiKeyEvent) -> Option<String> {
    if key.ctrl || key.meta {
        return None;
    }
    if key.name == "space" {
        return Some(" ".to_string());
    }
    if utf16_len(&key.name) == 1 && key.name.as_str() >= " " {
        return Some(if key.shift {
            key.name.to_uppercase()
        } else {
            key.name.clone()
        });
    }
    if utf16_len(&key.sequence) == 1 && key.sequence.as_str() >= " " {
        return Some(key.sequence.clone());
    }
    None
}

fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn printable_keys_and_clamping_follow_the_original() {
        let key = |name: &str, shift: bool, ctrl: bool, sequence: &str| TuiKeyEvent {
            name: name.to_string(),
            ctrl,
            meta: false,
            shift,
            sequence: sequence.to_string(),
        };
        assert_eq!(
            printable_key(&key("a", false, false, "a")),
            Some("a".to_string())
        );
        assert_eq!(
            printable_key(&key("i", true, false, "I")),
            Some("I".to_string())
        );
        assert_eq!(
            printable_key(&key("space", false, false, " ")),
            Some(" ".to_string())
        );
        assert_eq!(printable_key(&key("u", false, true, "")), None);
        assert_eq!(printable_key(&key("return", false, false, "\r")), None);
        assert_eq!(
            printable_key(&key("", false, false, "x")),
            Some("x".to_string())
        );
        assert_eq!(clamp_index(-1, 3), 0);
        assert_eq!(clamp_index(5, 3), 2);
        assert_eq!(clamp_index(1, 0), 0);
    }
}
