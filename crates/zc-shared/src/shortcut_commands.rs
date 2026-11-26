//! Port of `packages/shared/src/shortcutCommands.ts`: the shortcut command table and the binding
//! serialization format, the single data source of every shortcut in the repository.
//!
//! Design constraints:
//! - This file holds pure data and pure functions only, with no DOM / Electron dependency, so
//!   renderer / main / services share it.
//! - The same binding string is used for `setting.json` persistence, renderer matching and as
//!   the Electron menu accelerator.
//! - Knowledge of key names lives here only; consumers (useAppKeyboard, the settings page, the
//!   menu) must not parse key names themselves.

use serde::{Deserialize, Serialize};

/// The dispatch channel of a shortcut command: `window` = renderer keyboard dispatch (the same
/// on all three ends); `menu` = the desktop application menu accelerator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ShortcutChannel {
    /// `"window"`
    Window,
    /// `"menu"`
    Menu,
}

/// The id of a configurable shortcut command, one per entry of [`SHORTCUT_COMMANDS`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ShortcutCommandId {
    /// `"toggleInterfaceMode"`
    ToggleInterfaceMode,
    /// `"openOnboarding"`
    OpenOnboarding,
    /// `"openCommandCenter"`
    OpenCommandCenter,
    /// `"openSettings"`
    OpenSettings,
    /// `"findInTask"`
    FindInTask,
    /// `"toggleSidebar"`
    ToggleSidebar,
    /// `"switchTheme"`
    SwitchTheme,
    /// `"toggleTerminal"`
    ToggleTerminal,
    /// `"toggleSidePane"`
    ToggleSidePane,
    /// `"toggleSidePaneFullView"`
    ToggleSidePaneFullView,
    /// `"previousConversation"`
    PreviousConversation,
    /// `"nextConversation"`
    NextConversation,
    /// `"navigateBack"`
    NavigateBack,
    /// `"navigateForward"`
    NavigateForward,
    /// `"openModelMenu"`
    OpenModelMenu,
    /// `"cycleSessionMode"`
    CycleSessionMode,
    /// `"cycleThoughtLevel"`
    CycleThoughtLevel,
    /// `"newTask"`
    NewTask,
    /// `"openWorkspace"`
    OpenWorkspace,
    /// `"closeActiveContext"`
    CloseActiveContext,
    /// `"zoomIn"`
    ZoomIn,
    /// `"zoomOut"`
    ZoomOut,
    /// `"resetZoom"`
    ResetZoom,
    /// `"composerSend"`
    ComposerSend,
    /// `"composerInsertNewline"`
    ComposerInsertNewline,
}

impl ShortcutCommandId {
    /// The id as written in settings.
    pub fn as_str(self) -> &'static str {
        match self {
            ShortcutCommandId::ToggleInterfaceMode => "toggleInterfaceMode",
            ShortcutCommandId::OpenOnboarding => "openOnboarding",
            ShortcutCommandId::OpenCommandCenter => "openCommandCenter",
            ShortcutCommandId::OpenSettings => "openSettings",
            ShortcutCommandId::FindInTask => "findInTask",
            ShortcutCommandId::ToggleSidebar => "toggleSidebar",
            ShortcutCommandId::SwitchTheme => "switchTheme",
            ShortcutCommandId::ToggleTerminal => "toggleTerminal",
            ShortcutCommandId::ToggleSidePane => "toggleSidePane",
            ShortcutCommandId::ToggleSidePaneFullView => "toggleSidePaneFullView",
            ShortcutCommandId::PreviousConversation => "previousConversation",
            ShortcutCommandId::NextConversation => "nextConversation",
            ShortcutCommandId::NavigateBack => "navigateBack",
            ShortcutCommandId::NavigateForward => "navigateForward",
            ShortcutCommandId::OpenModelMenu => "openModelMenu",
            ShortcutCommandId::CycleSessionMode => "cycleSessionMode",
            ShortcutCommandId::CycleThoughtLevel => "cycleThoughtLevel",
            ShortcutCommandId::NewTask => "newTask",
            ShortcutCommandId::OpenWorkspace => "openWorkspace",
            ShortcutCommandId::CloseActiveContext => "closeActiveContext",
            ShortcutCommandId::ZoomIn => "zoomIn",
            ShortcutCommandId::ZoomOut => "zoomOut",
            ShortcutCommandId::ResetZoom => "resetZoom",
            ShortcutCommandId::ComposerSend => "composerSend",
            ShortcutCommandId::ComposerInsertNewline => "composerInsertNewline",
        }
    }
}

/// The scope of a command: `global` = global dispatch (useAppKeyboard / menu accelerator);
/// `composer` = consumed by the Lexical keyboard plugin while the chat input has focus, invisible
/// to every other dispatcher. Enter-family keys can therefore safely be in the table: their
/// blast radius is limited to the input box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ShortcutScope {
    /// `"global"`
    Global,
    /// `"composer"`
    Composer,
}

/// One command of the table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShortcutCommandEntry {
    /// The command id.
    pub id: ShortcutCommandId,
    /// The dispatch channel.
    pub channel: ShortcutChannel,
    /// The scope; `global` when absent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scope: Option<ShortcutScope>,
    /// The default bindings, serialized in canonical form; several mean several defaults (an
    /// override replaces the whole group).
    pub default_bindings: &'static [&'static str],
}

const fn entry(
    id: ShortcutCommandId,
    channel: ShortcutChannel,
    default_bindings: &'static [&'static str],
) -> ShortcutCommandEntry {
    ShortcutCommandEntry {
        id,
        channel,
        scope: None,
        default_bindings,
    }
}

/// The command table: the single source of truth of shortcut commands.
/// Note: navigateBack / navigateForward are history back / forward; previousConversation /
/// nextConversation are "previous / next task" (an early prototype mixed the two up; this table
/// is authoritative).
pub const SHORTCUT_COMMANDS: &[ShortcutCommandEntry] = &[
    entry(
        ShortcutCommandId::OpenCommandCenter,
        ShortcutChannel::Window,
        &["CmdOrCtrl+k", "CmdOrCtrl+Shift+p"],
    ),
    // Open the settings page: mac Cmd+, / win and linux Ctrl+, (the system convention, as in
    // macOS Settings... and VSCode).
    entry(
        ShortcutCommandId::OpenSettings,
        ShortcutChannel::Window,
        &["CmdOrCtrl+,"],
    ),
    entry(
        ShortcutCommandId::FindInTask,
        ShortcutChannel::Window,
        &["CmdOrCtrl+f"],
    ),
    entry(
        ShortcutCommandId::ToggleSidebar,
        ShortcutChannel::Window,
        &["CmdOrCtrl+b"],
    ),
    entry(
        ShortcutCommandId::SwitchTheme,
        ShortcutChannel::Window,
        &["CmdOrCtrl+Shift+l"],
    ),
    entry(
        ShortcutCommandId::ToggleTerminal,
        ShortcutChannel::Window,
        &["CmdOrCtrl+j"],
    ),
    entry(
        ShortcutCommandId::ToggleSidePane,
        ShortcutChannel::Window,
        &["CmdOrCtrl+Alt+b"],
    ),
    // Side Pane full view (only the desktop registers a handler): mac Shift+Cmd+F / win and
    // linux Ctrl+Shift+F.
    entry(
        ShortcutCommandId::ToggleSidePaneFullView,
        ShortcutChannel::Window,
        &["CmdOrCtrl+Shift+f"],
    ),
    entry(
        ShortcutCommandId::PreviousConversation,
        ShortcutChannel::Window,
        &["CmdOrCtrl+Shift+["],
    ),
    entry(
        ShortcutCommandId::NextConversation,
        ShortcutChannel::Window,
        &["CmdOrCtrl+Shift+]"],
    ),
    entry(
        ShortcutCommandId::NavigateBack,
        ShortcutChannel::Window,
        &["CmdOrCtrl+["],
    ),
    entry(
        ShortcutCommandId::NavigateForward,
        ShortcutChannel::Window,
        &["CmdOrCtrl+]"],
    ),
    // Composer toolbar actions (formerly fixed hotkeys, now configurable): an explicit Ctrl
    // modifier (Ctrl on mac as well, the meaning of the old matchesCtrlShortcut), consumed by
    // the toolbar's window capture listener from the effective table.
    entry(
        ShortcutCommandId::OpenModelMenu,
        ShortcutChannel::Window,
        &["Ctrl+m"],
    ),
    entry(
        ShortcutCommandId::CycleSessionMode,
        ShortcutChannel::Window,
        &["Ctrl+Shift+m"],
    ),
    entry(
        ShortcutCommandId::CycleThoughtLevel,
        ShortcutChannel::Window,
        &["Ctrl+t"],
    ),
    entry(
        ShortcutCommandId::NewTask,
        ShortcutChannel::Menu,
        &["CmdOrCtrl+n"],
    ),
    entry(
        ShortcutCommandId::OpenWorkspace,
        ShortcutChannel::Menu,
        &["CmdOrCtrl+o"],
    ),
    entry(
        ShortcutCommandId::CloseActiveContext,
        ShortcutChannel::Menu,
        &["CmdOrCtrl+w"],
    ),
    entry(
        ShortcutCommandId::ZoomIn,
        ShortcutChannel::Menu,
        &["CmdOrCtrl+="],
    ),
    entry(
        ShortcutCommandId::ZoomOut,
        ShortcutChannel::Menu,
        &["CmdOrCtrl+-"],
    ),
    entry(
        ShortcutCommandId::ResetZoom,
        ShortcutChannel::Menu,
        &["CmdOrCtrl+0"],
    ),
    // Composer scope: consumed by the input box's Lexical plugin, never by useAppKeyboard or
    // the menu. The channel is only a type placeholder (renderer behaviour); dispatchers look
    // at the scope.
    ShortcutCommandEntry {
        id: ShortcutCommandId::ComposerSend,
        channel: ShortcutChannel::Window,
        scope: Some(ShortcutScope::Composer),
        default_bindings: &["Enter"],
    },
    ShortcutCommandEntry {
        id: ShortcutCommandId::ComposerInsertNewline,
        channel: ShortcutChannel::Window,
        scope: Some(ShortcutScope::Composer),
        default_bindings: &["Shift+Enter"],
    },
    entry(
        ShortcutCommandId::ToggleInterfaceMode,
        ShortcutChannel::Window,
        &["CmdOrCtrl+Shift+u"],
    ),
    entry(
        ShortcutCommandId::OpenOnboarding,
        ShortcutChannel::Window,
        &["CmdOrCtrl+Shift+o"],
    ),
];

/// The default bindings of a command id; an unknown command gets an empty list (the effective
/// table resolution ignores unknown commands as a whole).
pub fn get_default_shortcut_bindings(id: &str) -> &'static [&'static str] {
    SHORTCUT_COMMANDS
        .iter()
        .find(|entry| entry.id.as_str() == id)
        .map(|entry| entry.default_bindings)
        .unwrap_or(&[])
}

// ============================================================================
// Binding serialization format (a subset compatible with Electron accelerators)
// ============================================================================

/// A parsed binding: the modifier switches plus the normalized key name.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParsedShortcutBinding {
    /// `CmdOrCtrl`.
    pub cmd_or_ctrl: bool,
    /// `Ctrl`.
    pub ctrl: bool,
    /// `Alt`.
    pub alt: bool,
    /// `Shift`.
    pub shift: bool,
    /// `AltGr`.
    pub alt_gr: bool,
    /// The normalized key name: a lower-case letter / digit / symbol character
    /// (`= - [ ] , . / ; ' \` and the backtick) / a named key (F1..F12, ArrowUp, ...).
    pub key: String,
}

/// One modifier of [`MODIFIER_ORDER`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Modifier {
    CmdOrCtrl,
    Ctrl,
    Alt,
    Shift,
    AltGr,
}

/// The fixed order of modifiers when serializing.
const MODIFIER_ORDER: [(&str, Modifier); 5] = [
    ("CmdOrCtrl", Modifier::CmdOrCtrl),
    ("Ctrl", Modifier::Ctrl),
    ("Alt", Modifier::Alt),
    ("Shift", Modifier::Shift),
    ("AltGr", Modifier::AltGr),
];

impl ParsedShortcutBinding {
    fn flag(&self, modifier: Modifier) -> bool {
        match modifier {
            Modifier::CmdOrCtrl => self.cmd_or_ctrl,
            Modifier::Ctrl => self.ctrl,
            Modifier::Alt => self.alt,
            Modifier::Shift => self.shift,
            Modifier::AltGr => self.alt_gr,
        }
    }

    fn set_flag(&mut self, modifier: Modifier) {
        match modifier {
            Modifier::CmdOrCtrl => self.cmd_or_ctrl = true,
            Modifier::Ctrl => self.ctrl = true,
            Modifier::Alt => self.alt = true,
            Modifier::Shift => self.shift = true,
            Modifier::AltGr => self.alt_gr = true,
        }
    }
}

/// Menu-compatible aliases: Plus / Equal become `"="`, Minus becomes `"-"`.
const KEY_ALIASES: [(&str, &str); 3] = [("Plus", "="), ("Equal", "="), ("Minus", "-")];

/// `/^[a-z0-9[\]=\-,./;'\\`]$/`: one lower-case letter, digit or symbol. Upper-case letters are
/// invalid (recording and serialization always lower-case).
fn is_single_char_key(key: &str) -> bool {
    let mut chars = key.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) => {
            c.is_ascii_lowercase()
                || c.is_ascii_digit()
                || matches!(
                    c,
                    '[' | ']' | '=' | '-' | ',' | '.' | '/' | ';' | '\'' | '\\' | '`'
                )
        }
        _ => false,
    }
}

/// The allow-list of named keys (case-sensitive). Enter is for composer-scope commands.
const NAMED_KEYS: [&str; 23] = [
    "F1",
    "F2",
    "F3",
    "F4",
    "F5",
    "F6",
    "F7",
    "F8",
    "F9",
    "F10",
    "F11",
    "F12",
    "ArrowUp",
    "ArrowDown",
    "ArrowLeft",
    "ArrowRight",
    "Home",
    "End",
    "PageUp",
    "PageDown",
    "Delete",
    "Insert",
    "Enter",
];

/// Normalizes a key name: the normalized name when valid, `None` otherwise.
pub fn normalize_shortcut_key(raw_key: &str) -> Option<String> {
    let aliased = KEY_ALIASES
        .iter()
        .find(|(alias, _)| *alias == raw_key)
        .map(|(_, key)| *key)
        .unwrap_or(raw_key);
    if is_single_char_key(aliased) || NAMED_KEYS.contains(&aliased) {
        Some(aliased.to_owned())
    } else {
        None
    }
}

/// Parses a binding string. Lenient: modifier order does not matter (`"Shift+CmdOrCtrl+p"`
/// parses). Strict: the key must be in canonical form (upper-case letters, a bare `"+"` and
/// unknown named keys are invalid), and a repeated modifier is invalid.
pub fn parse_shortcut_binding(binding: &str) -> Option<ParsedShortcutBinding> {
    let tokens: Vec<&str> = binding.split('+').collect();
    // The last token must be the key; `"+"` itself is not a valid key (use `"="` or the alias
    // Plus), so an empty token from the split is invalid.
    let (key_token, modifiers) = tokens.split_last()?;
    if key_token.is_empty() {
        return None;
    }
    let mut parsed = ParsedShortcutBinding::default();
    for token in modifiers {
        let modifier = MODIFIER_ORDER
            .iter()
            .find(|(name, _)| name == token)
            .map(|(_, modifier)| *modifier);
        match modifier {
            // An unknown modifier (including Electron names such as Meta / Command) or a
            // repeated modifier is invalid.
            Some(modifier) if !parsed.flag(modifier) => parsed.set_flag(modifier),
            _ => return None,
        }
    }
    parsed.key = normalize_shortcut_key(key_token)?;
    Some(parsed)
}

/// Serializes to canonical form (modifiers in the fixed order plus the canonical key name);
/// `None` when any part is invalid.
pub fn serialize_shortcut_binding(parsed: &ParsedShortcutBinding) -> Option<String> {
    let key = normalize_shortcut_key(&parsed.key)?;
    let mut parts: Vec<&str> = MODIFIER_ORDER
        .iter()
        .filter(|(_, modifier)| parsed.flag(*modifier))
        .map(|(name, _)| *name)
        .collect();
    parts.push(&key);
    Some(parts.join("+"))
}

/// Whether a binding string is in valid canonical form (serializing its parse gives it back).
pub fn is_valid_shortcut_binding(binding: &str) -> bool {
    parse_shortcut_binding(binding)
        .and_then(|parsed| serialize_shortcut_binding(&parsed))
        .is_some_and(|text| text == binding)
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    fn round_trip(binding: &str) -> Option<String> {
        serialize_shortcut_binding(&parse_shortcut_binding(binding)?)
    }

    // From test/shortcutCommands.test.ts.
    #[test]
    fn parses_and_round_trips_canonical_bindings() {
        assert_eq!(
            round_trip("CmdOrCtrl+Shift+p").as_deref(),
            Some("CmdOrCtrl+Shift+p")
        );
        assert_eq!(
            round_trip("CmdOrCtrl+Alt+b").as_deref(),
            Some("CmdOrCtrl+Alt+b")
        );
        assert_eq!(round_trip("CmdOrCtrl+-").as_deref(), Some("CmdOrCtrl+-"));
    }

    #[test]
    fn modifier_order_is_lenient_and_output_fixed() {
        assert_eq!(
            round_trip("Shift+Alt+CmdOrCtrl+b").as_deref(),
            Some("CmdOrCtrl+Alt+Shift+b")
        );
    }

    #[test]
    fn aliases_become_character_keys() {
        let key = |binding: &str| parse_shortcut_binding(binding).map(|parsed| parsed.key);
        assert_eq!(key("CmdOrCtrl+Plus").as_deref(), Some("="));
        assert_eq!(key("CmdOrCtrl+Equal").as_deref(), Some("="));
        assert_eq!(key("CmdOrCtrl+Minus").as_deref(), Some("-"));
        assert_eq!(round_trip("CmdOrCtrl+Plus").as_deref(), Some("CmdOrCtrl+="));
    }

    #[test]
    fn accepts_symbol_and_digit_keys() {
        for binding in [
            "CmdOrCtrl+=",
            "CmdOrCtrl+-",
            "CmdOrCtrl+0",
            "CmdOrCtrl+Shift+]",
        ] {
            assert!(is_valid_shortcut_binding(binding), "{binding}");
        }
    }

    #[test]
    fn rejects_invalid_input() {
        let cases = [
            "CmdOrCtrl+P",
            "CmdOrCtrl+Shift+P",
            "",
            "CmdOrCtrl++",
            "CmdOrCtrl",
            "CmdOrCtrl+",
            "+",
            "CmdOrCtrl+\u{df}",
            "CmdOrCtrl+CmdOrCtrl+k",
            "Meta+k",
            "Command+k",
            "CmdOrCtrl+arrowup",
            "CmdOrCtrl+F13",
            "enter",
        ];
        for binding in cases {
            assert_eq!(parse_shortcut_binding(binding), None, "{binding}");
        }
    }

    #[test]
    fn single_keys_and_named_keys() {
        assert_eq!(round_trip("F5").as_deref(), Some("F5"));
        assert_eq!(round_trip("]").as_deref(), Some("]"));
        assert_eq!(
            parse_shortcut_binding("CmdOrCtrl+ArrowUp")
                .map(|parsed| parsed.key)
                .as_deref(),
            Some("ArrowUp")
        );
        assert_eq!(round_trip("Enter").as_deref(), Some("Enter"));
        assert_eq!(round_trip("Shift+Enter").as_deref(), Some("Shift+Enter"));
        assert_eq!(
            round_trip("CmdOrCtrl+Enter").as_deref(),
            Some("CmdOrCtrl+Enter")
        );
    }

    #[test]
    fn table_ids_are_unique_and_defaults_valid() {
        let mut ids = HashSet::new();
        for entry in SHORTCUT_COMMANDS {
            assert!(ids.insert(entry.id));
            assert!(!entry.default_bindings.is_empty());
            for binding in entry.default_bindings {
                assert!(is_valid_shortcut_binding(binding), "{binding}");
            }
        }
        assert_eq!(ids.len(), 25);
        assert!(get_default_shortcut_bindings("doesNotExist").is_empty());
    }

    #[test]
    fn side_pane_full_view_binding() {
        let entry = SHORTCUT_COMMANDS
            .iter()
            .find(|entry| entry.id == ShortcutCommandId::ToggleSidePaneFullView)
            .expect("listed");
        assert_eq!(entry.channel, ShortcutChannel::Window);
        assert_eq!(
            get_default_shortcut_bindings("toggleSidePaneFullView"),
            &["CmdOrCtrl+Shift+f"]
        );
    }
}
