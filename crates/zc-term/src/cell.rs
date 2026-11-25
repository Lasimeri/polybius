//! The unit of the terminal grid: colours, attributes, styles and cells.
//!
//! A [`Cell`] holds one grapheme cluster as a [`CompactStr`] (stored inline up to
//! [`INLINE_CAP`] bytes, boxed above that), its display width (0, 1 or 2) and a [`Style`]. A
//! wide cluster occupies two cells: the first holds the text with `width == 2`, the second is a
//! continuation cell with empty text and `width == 0`. The grid keeps that pairing intact.

use std::fmt;
use std::ops::{BitAnd, BitOr, BitOrAssign, Deref, Not};

use crate::width::{grapheme_width, graphemes};

/// A terminal colour.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Color {
    /// The terminal's own default foreground or background (SGR 39 / 49).
    #[default]
    Default,
    /// A palette index: 0..=7 standard, 8..=15 bright, 16..=231 colour cube, 232..=255 greys.
    Indexed(u8),
    /// A 24-bit colour.
    Rgb(u8, u8, u8),
}

/// How many colours the terminal can show; decides how [`Color::Rgb`] is written out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ColorDepth {
    /// The 16 palette colours (SGR 30..37, 90..97).
    Ansi16,
    /// The 256-colour palette (SGR 38;5;n).
    Ansi256,
    /// 24-bit colour (SGR 38;2;r;g;b).
    #[default]
    TrueColor,
}

/// The sixteen standard colours as xterm's default palette shows them.
const ANSI16_RGB: [(u8, u8, u8); 16] = [
    (0, 0, 0),
    (205, 0, 0),
    (0, 205, 0),
    (205, 205, 0),
    (0, 0, 238),
    (205, 0, 205),
    (0, 205, 205),
    (229, 229, 229),
    (127, 127, 127),
    (255, 0, 0),
    (0, 255, 0),
    (255, 255, 0),
    (92, 92, 255),
    (255, 0, 255),
    (0, 255, 255),
    (255, 255, 255),
];

/// Channel levels of the 6x6x6 colour cube (palette indices 16..=231).
const CUBE_LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];

fn distance_sq(a: (u8, u8, u8), b: (u8, u8, u8)) -> i32 {
    let d = |x: u8, y: u8| i32::from(x) - i32::from(y);
    let (dr, dg, db) = (d(a.0, b.0), d(a.1, b.1), d(a.2, b.2));
    dr * dr + dg * dg + db * db
}

fn cube_index(channel: u8) -> usize {
    let mut best = 0usize;
    let mut best_distance = i32::MAX;
    for (index, level) in CUBE_LEVELS.iter().enumerate() {
        let distance = (i32::from(channel) - i32::from(*level)).abs();
        if distance < best_distance {
            best = index;
            best_distance = distance;
        }
    }
    best
}

impl Color {
    /// A 24-bit colour.
    pub const fn rgb(r: u8, g: u8, b: u8) -> Color {
        Color::Rgb(r, g, b)
    }

    /// A 24-bit colour from `0xRRGGBB`.
    pub const fn from_hex(hex: u32) -> Color {
        Color::Rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
    }

    /// The colour as RGB, or `None` for [`Color::Default`] (the terminal decides). Palette
    /// colours use xterm's default palette; the 16 standard colours of a real terminal may
    /// differ.
    pub fn to_rgb(self) -> Option<(u8, u8, u8)> {
        match self {
            Color::Default => None,
            Color::Rgb(r, g, b) => Some((r, g, b)),
            Color::Indexed(n) if n < 16 => Some(ANSI16_RGB[usize::from(n)]),
            Color::Indexed(n) if n < 232 => {
                let i = usize::from(n - 16);
                Some((
                    CUBE_LEVELS[i / 36],
                    CUBE_LEVELS[(i / 6) % 6],
                    CUBE_LEVELS[i % 6],
                ))
            }
            Color::Indexed(n) => {
                let grey = 8 + 10 * (n - 232);
                Some((grey, grey, grey))
            }
        }
    }

    /// The nearest colour the given depth can show. [`Color::Default`] and colours that already
    /// fit are returned unchanged.
    pub fn downgrade(self, depth: ColorDepth) -> Color {
        match (depth, self) {
            (ColorDepth::TrueColor, _) | (_, Color::Default) => self,
            (ColorDepth::Ansi256, Color::Rgb(r, g, b)) => Color::Indexed(nearest_256(r, g, b)),
            (ColorDepth::Ansi256, Color::Indexed(_)) => self,
            (ColorDepth::Ansi16, Color::Indexed(n)) if n < 16 => self,
            (ColorDepth::Ansi16, other) => match other.to_rgb() {
                Some(rgb) => Color::Indexed(nearest_16(rgb)),
                None => other,
            },
        }
    }
}

fn nearest_16(rgb: (u8, u8, u8)) -> u8 {
    let mut best = 0u8;
    let mut best_distance = i32::MAX;
    for (index, candidate) in ANSI16_RGB.iter().enumerate() {
        let distance = distance_sq(rgb, *candidate);
        if distance < best_distance {
            best = index as u8;
            best_distance = distance;
        }
    }
    best
}

fn nearest_256(r: u8, g: u8, b: u8) -> u8 {
    let (ri, gi, bi) = (cube_index(r), cube_index(g), cube_index(b));
    let cube = (CUBE_LEVELS[ri], CUBE_LEVELS[gi], CUBE_LEVELS[bi]);
    let cube_distance = distance_sq((r, g, b), cube);
    let average = (u32::from(r) + u32::from(g) + u32::from(b)) / 3;
    let grey_step = (average.saturating_sub(3) / 10).min(23) as u8;
    let grey_level = 8 + 10 * grey_step;
    let grey_distance = distance_sq((r, g, b), (grey_level, grey_level, grey_level));
    if grey_distance < cube_distance {
        232 + grey_step
    } else {
        (16 + 36 * ri + 6 * gi + bi) as u8
    }
}

impl ColorDepth {
    /// Decides the depth from the values of `COLORTERM` and `TERM`: `truecolor` or `24bit` in
    /// `COLORTERM`, or a `TERM` ending in `-direct`, mean 24-bit; a `TERM` containing `256color`
    /// means 256 colours; `linux`, `vt100`, `vt220`, `ansi`, `dumb` and `cons25` mean 16; any
    /// other terminal is assumed to have 256.
    pub fn from_env_values(colorterm: Option<&str>, term: Option<&str>) -> ColorDepth {
        let colorterm = colorterm.unwrap_or("").to_ascii_lowercase();
        if colorterm.contains("truecolor") || colorterm.contains("24bit") {
            return ColorDepth::TrueColor;
        }
        let term = term.unwrap_or("");
        if term.ends_with("-direct") {
            return ColorDepth::TrueColor;
        }
        if term.contains("256color") {
            return ColorDepth::Ansi256;
        }
        match term {
            "" | "dumb" | "linux" | "vt100" | "vt220" | "ansi" | "cons25" => ColorDepth::Ansi16,
            _ => ColorDepth::Ansi256,
        }
    }

    /// Parses the value of the `ZC_COLOR` override: `truecolor`, `256` or `16`.
    pub fn parse_override(value: &str) -> Option<ColorDepth> {
        match value.trim().to_ascii_lowercase().as_str() {
            "truecolor" | "24bit" | "rgb" => Some(ColorDepth::TrueColor),
            "256" | "256color" => Some(ColorDepth::Ansi256),
            "16" | "ansi" => Some(ColorDepth::Ansi16),
            _ => None,
        }
    }

    /// Reads `ZC_COLOR`, `COLORTERM` and `TERM` from the environment.
    pub fn detect() -> ColorDepth {
        if let Some(depth) = std::env::var("ZC_COLOR")
            .ok()
            .as_deref()
            .and_then(Self::parse_override)
        {
            return depth;
        }
        let colorterm = std::env::var("COLORTERM").ok();
        let term = std::env::var("TERM").ok();
        Self::from_env_values(colorterm.as_deref(), term.as_deref())
    }
}

/// A set of text attributes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Attrs(u8);

impl Attrs {
    /// No attributes.
    pub const NONE: Attrs = Attrs(0);
    /// Bold (SGR 1).
    pub const BOLD: Attrs = Attrs(1);
    /// Dim or faint (SGR 2).
    pub const DIM: Attrs = Attrs(1 << 1);
    /// Italic (SGR 3).
    pub const ITALIC: Attrs = Attrs(1 << 2);
    /// Underline (SGR 4).
    pub const UNDERLINE: Attrs = Attrs(1 << 3);
    /// Reverse video (SGR 7).
    pub const REVERSE: Attrs = Attrs(1 << 4);
    /// Strike-through (SGR 9).
    pub const STRIKE: Attrs = Attrs(1 << 5);
    /// Every attribute.
    pub const ALL: Attrs = Attrs(0b11_1111);

    /// The raw bits (bit 0 bold, 1 dim, 2 italic, 3 underline, 4 reverse, 5 strike).
    pub const fn bits(self) -> u8 {
        self.0
    }

    /// Builds a set from raw bits; bits outside the six attributes are dropped.
    pub const fn from_bits(bits: u8) -> Attrs {
        Attrs(bits & Attrs::ALL.0)
    }

    /// True when no attribute is set.
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// True when every attribute of `other` is in this set.
    pub const fn contains(self, other: Attrs) -> bool {
        self.0 & other.0 == other.0
    }

    /// The union of both sets.
    pub const fn union(self, other: Attrs) -> Attrs {
        Attrs(self.0 | other.0)
    }

    /// This set without the attributes of `other`.
    pub const fn without(self, other: Attrs) -> Attrs {
        Attrs(self.0 & !other.0)
    }

    /// Adds the attributes of `other`.
    pub fn insert(&mut self, other: Attrs) {
        self.0 |= other.0;
    }

    /// Removes the attributes of `other`.
    pub fn remove(&mut self, other: Attrs) {
        self.0 &= !other.0;
    }
}

impl BitOr for Attrs {
    type Output = Attrs;
    fn bitor(self, rhs: Attrs) -> Attrs {
        self.union(rhs)
    }
}

impl BitOrAssign for Attrs {
    fn bitor_assign(&mut self, rhs: Attrs) {
        self.insert(rhs);
    }
}

impl BitAnd for Attrs {
    type Output = Attrs;
    fn bitand(self, rhs: Attrs) -> Attrs {
        Attrs(self.0 & rhs.0)
    }
}

impl Not for Attrs {
    type Output = Attrs;
    fn not(self) -> Attrs {
        Attrs(!self.0 & Attrs::ALL.0)
    }
}

/// Foreground, background and attributes of a cell.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Style {
    /// Foreground colour.
    pub fg: Color,
    /// Background colour.
    pub bg: Color,
    /// Text attributes.
    pub attrs: Attrs,
}

impl Style {
    /// Default colours, no attributes.
    pub const DEFAULT: Style = Style {
        fg: Color::Default,
        bg: Color::Default,
        attrs: Attrs::NONE,
    };

    /// The default style.
    pub const fn new() -> Style {
        Style::DEFAULT
    }

    /// This style with the foreground colour replaced.
    pub const fn fg(mut self, color: Color) -> Style {
        self.fg = color;
        self
    }

    /// This style with the background colour replaced.
    pub const fn bg(mut self, color: Color) -> Style {
        self.bg = color;
        self
    }

    /// This style with the given attributes added.
    pub const fn with_attrs(mut self, attrs: Attrs) -> Style {
        self.attrs = self.attrs.union(attrs);
        self
    }

    /// This style with the given attributes removed.
    pub const fn without_attrs(mut self, attrs: Attrs) -> Style {
        self.attrs = self.attrs.without(attrs);
        self
    }

    /// Adds bold.
    pub const fn bold(self) -> Style {
        self.with_attrs(Attrs::BOLD)
    }

    /// Adds dim.
    pub const fn dim(self) -> Style {
        self.with_attrs(Attrs::DIM)
    }

    /// Adds italic.
    pub const fn italic(self) -> Style {
        self.with_attrs(Attrs::ITALIC)
    }

    /// Adds underline.
    pub const fn underline(self) -> Style {
        self.with_attrs(Attrs::UNDERLINE)
    }

    /// Adds reverse video.
    pub const fn reverse(self) -> Style {
        self.with_attrs(Attrs::REVERSE)
    }

    /// Adds strike-through.
    pub const fn strike(self) -> Style {
        self.with_attrs(Attrs::STRIKE)
    }

    /// True for the default style.
    pub fn is_default(&self) -> bool {
        *self == Style::DEFAULT
    }

    /// Lays `over` on top of this style: a colour of `over` that is not `Default` replaces the
    /// colour here, and the attributes are united.
    pub fn patch(self, over: Style) -> Style {
        Style {
            fg: if over.fg == Color::Default {
                self.fg
            } else {
                over.fg
            },
            bg: if over.bg == Color::Default {
                self.bg
            } else {
                over.bg
            },
            attrs: self.attrs.union(over.attrs),
        }
    }
}

/// Bytes a [`CompactStr`] stores without allocating.
pub const INLINE_CAP: usize = 8;

/// A short string: inline up to [`INLINE_CAP`] bytes, boxed above.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct CompactStr(Repr);

#[derive(Clone, PartialEq, Eq, Hash)]
enum Repr {
    /// `len` bytes of valid UTF-8 in `bytes`; the bytes past `len` are zero.
    Inline {
        len: u8,
        bytes: [u8; INLINE_CAP],
    },
    Heap(Box<str>),
}

impl CompactStr {
    /// The empty string.
    pub const fn empty() -> CompactStr {
        CompactStr(Repr::Inline {
            len: 0,
            bytes: [0; INLINE_CAP],
        })
    }

    /// Copies `text`, inline when it is at most [`INLINE_CAP`] bytes.
    pub fn new(text: &str) -> CompactStr {
        if text.len() <= INLINE_CAP {
            let mut bytes = [0u8; INLINE_CAP];
            bytes[..text.len()].copy_from_slice(text.as_bytes());
            CompactStr(Repr::Inline {
                len: text.len() as u8,
                bytes,
            })
        } else {
            CompactStr(Repr::Heap(text.into()))
        }
    }

    /// The text.
    pub fn as_str(&self) -> &str {
        match &self.0 {
            Repr::Inline { len, bytes } => {
                std::str::from_utf8(&bytes[..usize::from(*len)]).unwrap_or_default()
            }
            Repr::Heap(text) => text,
        }
    }

    /// True when the text is stored inline (no allocation).
    pub fn is_inline(&self) -> bool {
        matches!(self.0, Repr::Inline { .. })
    }
}

impl Default for CompactStr {
    fn default() -> Self {
        CompactStr::empty()
    }
}

impl Deref for CompactStr {
    type Target = str;
    fn deref(&self) -> &str {
        self.as_str()
    }
}

impl From<&str> for CompactStr {
    fn from(text: &str) -> Self {
        CompactStr::new(text)
    }
}

impl fmt::Debug for CompactStr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self.as_str(), f)
    }
}

impl fmt::Display for CompactStr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// One cell of the grid.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cell {
    /// The grapheme cluster shown here; empty for a continuation cell.
    pub text: CompactStr,
    /// Columns the cluster covers: 1 or 2 in the cell that holds the text, 0 in the continuation
    /// cell that follows a wide cluster.
    pub width: u8,
    /// Colours and attributes.
    pub style: Style,
}

impl Default for Cell {
    fn default() -> Self {
        Cell::blank(Style::DEFAULT)
    }
}

impl Cell {
    /// A space with the given style.
    pub fn blank(style: Style) -> Cell {
        Cell {
            text: CompactStr::new(" "),
            width: 1,
            style,
        }
    }

    /// The second cell of a wide cluster: no text, width 0.
    pub fn continuation(style: Style) -> Cell {
        Cell {
            text: CompactStr::empty(),
            width: 0,
            style,
        }
    }

    /// A cell for the first grapheme cluster of `text`, with its width from
    /// [`crate::width::grapheme_width`]. A cluster that has no width (empty text, control
    /// characters, a lone zero-width character) becomes a blank cell, so a cell can never carry
    /// something that moves the terminal's cursor. Only the first cluster is kept.
    ///
    /// For a wide cluster the caller (the grid) is responsible for the continuation cell.
    pub fn new(text: &str, style: Style) -> Cell {
        let first = graphemes(text).next().unwrap_or("");
        match grapheme_width(first) {
            0 => Cell::blank(style),
            width => Cell {
                text: CompactStr::new(first),
                width: width as u8,
                style,
            },
        }
    }

    /// The text of the cell.
    pub fn text(&self) -> &str {
        self.text.as_str()
    }

    /// True for the continuation half of a wide cluster.
    pub fn is_continuation(&self) -> bool {
        self.width == 0
    }

    /// True for the text-holding half of a wide cluster.
    pub fn is_wide(&self) -> bool {
        self.width == 2
    }

    /// True for a single space, whatever its style.
    pub fn is_blank(&self) -> bool {
        self.width == 1 && self.text.as_str() == " "
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attrs_set_algebra() {
        let mut a = Attrs::BOLD | Attrs::ITALIC;
        assert!(a.contains(Attrs::BOLD));
        assert!(a.contains(Attrs::BOLD | Attrs::ITALIC));
        assert!(!a.contains(Attrs::DIM));
        a.insert(Attrs::DIM);
        a.remove(Attrs::BOLD);
        assert_eq!(a, Attrs::DIM | Attrs::ITALIC);
        assert!(Attrs::NONE.is_empty());
        assert_eq!(a & Attrs::DIM, Attrs::DIM);
        assert_eq!(!Attrs::NONE, Attrs::ALL);
        assert_eq!(Attrs::from_bits(0xff), Attrs::ALL);
        assert_eq!(Attrs::ALL.bits(), 0b11_1111);
        assert_eq!(Attrs::ALL.without(Attrs::UNDERLINE).bits(), 0b11_0111);
        let mut b = Attrs::NONE;
        b |= Attrs::STRIKE | Attrs::REVERSE;
        assert_eq!(b.bits(), 0b11_0000);
    }

    #[test]
    fn style_builders_and_patch() {
        let base = Style::new().fg(Color::Indexed(2)).bold();
        assert_eq!(base.fg, Color::Indexed(2));
        assert!(base.attrs.contains(Attrs::BOLD));
        let over = Style::new().bg(Color::rgb(1, 2, 3)).italic();
        let merged = base.patch(over);
        assert_eq!(merged.fg, Color::Indexed(2));
        assert_eq!(merged.bg, Color::Rgb(1, 2, 3));
        assert_eq!(merged.attrs, Attrs::BOLD | Attrs::ITALIC);
        assert!(Style::default().is_default());
        assert!(!base.is_default());
        let removed = merged.without_attrs(Attrs::BOLD);
        assert_eq!(removed.attrs, Attrs::ITALIC);
        let all = Style::new().dim().underline().reverse().strike();
        assert_eq!(
            all.attrs,
            Attrs::DIM | Attrs::UNDERLINE | Attrs::REVERSE | Attrs::STRIKE
        );
        // A default colour in the overlay keeps the base colour.
        assert_eq!(base.patch(Style::DEFAULT), base);
    }

    #[test]
    fn color_hex_and_palette_rgb() {
        assert_eq!(Color::from_hex(0x12_34_56), Color::Rgb(0x12, 0x34, 0x56));
        assert_eq!(Color::Default.to_rgb(), None);
        assert_eq!(Color::Indexed(0).to_rgb(), Some((0, 0, 0)));
        assert_eq!(Color::Indexed(15).to_rgb(), Some((255, 255, 255)));
        assert_eq!(Color::Indexed(16).to_rgb(), Some((0, 0, 0)));
        assert_eq!(Color::Indexed(231).to_rgb(), Some((255, 255, 255)));
        assert_eq!(Color::Indexed(196).to_rgb(), Some((255, 0, 0)));
        assert_eq!(Color::Indexed(232).to_rgb(), Some((8, 8, 8)));
        assert_eq!(Color::Indexed(255).to_rgb(), Some((238, 238, 238)));
    }

    #[test]
    fn downgrade_to_256_and_16() {
        let red = Color::Rgb(255, 0, 0);
        assert_eq!(red.downgrade(ColorDepth::TrueColor), red);
        assert_eq!(red.downgrade(ColorDepth::Ansi256), Color::Indexed(196));
        assert_eq!(red.downgrade(ColorDepth::Ansi16), Color::Indexed(9));
        assert_eq!(
            Color::Rgb(0, 0, 0).downgrade(ColorDepth::Ansi256),
            Color::Indexed(16)
        );
        assert_eq!(
            Color::Rgb(128, 128, 128).downgrade(ColorDepth::Ansi256),
            Color::Indexed(244)
        );
        assert_eq!(
            Color::Rgb(250, 250, 250).downgrade(ColorDepth::Ansi256),
            Color::Indexed(231)
        );
        assert_eq!(Color::Default.downgrade(ColorDepth::Ansi16), Color::Default);
        assert_eq!(
            Color::Indexed(4).downgrade(ColorDepth::Ansi16),
            Color::Indexed(4)
        );
        assert_eq!(
            Color::Indexed(200).downgrade(ColorDepth::Ansi256),
            Color::Indexed(200)
        );
        // A palette colour above 15 maps to the nearest of the sixteen.
        assert_eq!(
            Color::Indexed(196).downgrade(ColorDepth::Ansi16),
            Color::Indexed(9)
        );
        // The downgraded colour is never farther from the source than the colour 0.
        let source = (30u8, 144u8, 255u8);
        let Color::Indexed(n) =
            Color::Rgb(source.0, source.1, source.2).downgrade(ColorDepth::Ansi256)
        else {
            panic!("expected an indexed colour");
        };
        let shown = Color::Indexed(n)
            .to_rgb()
            .expect("indexed colours have rgb");
        assert!(distance_sq(source, shown) <= distance_sq(source, (0, 0, 0)));
    }

    #[test]
    fn colour_depth_from_environment_values() {
        use ColorDepth::*;
        assert_eq!(
            ColorDepth::from_env_values(Some("truecolor"), Some("xterm")),
            TrueColor
        );
        assert_eq!(ColorDepth::from_env_values(Some("24BIT"), None), TrueColor);
        assert_eq!(
            ColorDepth::from_env_values(None, Some("xterm-direct")),
            TrueColor
        );
        assert_eq!(
            ColorDepth::from_env_values(None, Some("xterm-256color")),
            Ansi256
        );
        assert_eq!(ColorDepth::from_env_values(None, Some("screen")), Ansi256);
        assert_eq!(ColorDepth::from_env_values(None, Some("linux")), Ansi16);
        assert_eq!(ColorDepth::from_env_values(None, None), Ansi16);
        assert_eq!(ColorDepth::parse_override("256"), Some(Ansi256));
        assert_eq!(ColorDepth::parse_override(" TrueColor "), Some(TrueColor));
        assert_eq!(ColorDepth::parse_override("16"), Some(Ansi16));
        assert_eq!(ColorDepth::parse_override("none"), None);
    }

    #[test]
    fn compact_str_inline_boundary() {
        let eight = CompactStr::new("abcdefgh");
        assert!(eight.is_inline());
        assert_eq!(eight.as_str(), "abcdefgh");
        let nine = CompactStr::new("abcdefghi");
        assert!(!nine.is_inline());
        assert_eq!(nine.as_str(), "abcdefghi");
        assert!(CompactStr::empty().is_inline());
        assert_eq!(CompactStr::empty().as_str(), "");
        assert_eq!(CompactStr::new("x"), CompactStr::from("x"));
        assert_ne!(CompactStr::new("x"), CompactStr::new("y"));
        assert_eq!(&*CompactStr::new("\u{6F22}"), "\u{6F22}");
        assert_eq!(format!("{}", CompactStr::new("ab")), "ab");
        assert_eq!(format!("{:?}", CompactStr::new("ab")), "\"ab\"");
        // A ZWJ family is 18 bytes: boxed, and equal to another copy.
        let family = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}";
        let boxed = CompactStr::new(family);
        assert!(!boxed.is_inline());
        assert_eq!(boxed, CompactStr::new(family));
    }

    #[test]
    fn cell_construction_rules() {
        let narrow = Cell::new("a", Style::DEFAULT);
        assert_eq!((narrow.text(), narrow.width), ("a", 1));
        let wide = Cell::new("\u{6F22}", Style::DEFAULT);
        assert_eq!((wide.text(), wide.width), ("\u{6F22}", 2));
        assert!(wide.is_wide());
        assert!(!wide.is_continuation());
        // Only the first cluster is kept.
        assert_eq!(Cell::new("abc", Style::DEFAULT).text(), "a");
        // Unprintable input becomes a blank, never a control character.
        for bad in ["", "\n", "\u{1b}", "\t", "\u{200B}"] {
            assert!(Cell::new(bad, Style::DEFAULT).is_blank(), "{bad:?}");
        }
        let cont = Cell::continuation(Style::DEFAULT);
        assert!(cont.is_continuation());
        assert_eq!(cont.text(), "");
        assert!(Cell::default().is_blank());
        let style = Style::new().bold();
        assert_eq!(Cell::blank(style).style, style);
        // Combining sequence stays one cell of width 1.
        let combining = Cell::new("e\u{0301}", Style::DEFAULT);
        assert_eq!((combining.text(), combining.width), ("e\u{0301}", 1));
    }
}
