//! Cross-platform global shortcut parsing, validation, and canonicalization.
//!
//! Canonical wire/storage format: `Control+Alt+Shift+Meta+<Key>` (only present modifiers included),
//! or empty string `""` when disabled. Default quick-send shortcut: `Control+Shift+Space`.

pub const DEFAULT_QUICK_SEND_SHORTCUT: &str = "Control+Shift+Space";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShortcutKey {
    A, B, C, D, E, F, G, H, I, J, K, L, M,
    N, O, P, Q, R, S, T, U, V, W, X, Y, Z,
    Digit0, Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9,
    F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11, F12,
    Space, Tab, Enter, Backspace, Delete,
    Up, Down, Left, Right,
    Minus, Equal, BracketLeft, BracketRight, Backslash,
    Semicolon, Quote, Comma, Period, Slash, Backquote,
}

impl ShortcutKey {
    pub fn canonical_name(self) -> &'static str {
        match self {
            Self::A => "A", Self::B => "B", Self::C => "C", Self::D => "D", Self::E => "E",
            Self::F => "F", Self::G => "G", Self::H => "H", Self::I => "I", Self::J => "J",
            Self::K => "K", Self::L => "L", Self::M => "M", Self::N => "N", Self::O => "O",
            Self::P => "P", Self::Q => "Q", Self::R => "R", Self::S => "S", Self::T => "T",
            Self::U => "U", Self::V => "V", Self::W => "W", Self::X => "X", Self::Y => "Y",
            Self::Z => "Z",
            Self::Digit0 => "0", Self::Digit1 => "1", Self::Digit2 => "2", Self::Digit3 => "3",
            Self::Digit4 => "4", Self::Digit5 => "5", Self::Digit6 => "6", Self::Digit7 => "7",
            Self::Digit8 => "8", Self::Digit9 => "9",
            Self::F1 => "F1", Self::F2 => "F2", Self::F3 => "F3", Self::F4 => "F4",
            Self::F5 => "F5", Self::F6 => "F6", Self::F7 => "F7", Self::F8 => "F8",
            Self::F9 => "F9", Self::F10 => "F10", Self::F11 => "F11", Self::F12 => "F12",
            Self::Space => "Space",
            Self::Tab => "Tab",
            Self::Enter => "Enter",
            Self::Backspace => "Backspace",
            Self::Delete => "Delete",
            Self::Up => "Up",
            Self::Down => "Down",
            Self::Left => "Left",
            Self::Right => "Right",
            Self::Minus => "Minus",
            Self::Equal => "Equal",
            Self::BracketLeft => "BracketLeft",
            Self::BracketRight => "BracketRight",
            Self::Backslash => "Backslash",
            Self::Semicolon => "Semicolon",
            Self::Quote => "Quote",
            Self::Comma => "Comma",
            Self::Period => "Period",
            Self::Slash => "Slash",
            Self::Backquote => "Backquote",
        }
    }

    pub fn is_function_key(self) -> bool {
        matches!(
            self,
            Self::F1 | Self::F2 | Self::F3 | Self::F4 | Self::F5 | Self::F6
                | Self::F7 | Self::F8 | Self::F9 | Self::F10 | Self::F11 | Self::F12
        )
    }

    pub fn parse(token: &str) -> Option<Self> {
        let lower = token.trim().to_ascii_lowercase();
        match lower.as_str() {
            "a" | "keya" => Some(Self::A),
            "b" | "keyb" => Some(Self::B),
            "c" | "keyc" => Some(Self::C),
            "d" | "keyd" => Some(Self::D),
            "e" | "keye" => Some(Self::E),
            "f" | "keyf" => Some(Self::F),
            "g" | "keyg" => Some(Self::G),
            "h" | "keyh" => Some(Self::H),
            "i" | "keyi" => Some(Self::I),
            "j" | "keyj" => Some(Self::J),
            "k" | "keyk" => Some(Self::K),
            "l" | "keyl" => Some(Self::L),
            "m" | "keym" => Some(Self::M),
            "n" | "keyn" => Some(Self::N),
            "o" | "keyo" => Some(Self::O),
            "p" | "keyp" => Some(Self::P),
            "q" | "keyq" => Some(Self::Q),
            "r" | "keyr" => Some(Self::R),
            "s" | "keys" => Some(Self::S),
            "t" | "keyt" => Some(Self::T),
            "u" | "keyu" => Some(Self::U),
            "v" | "keyv" => Some(Self::V),
            "w" | "keyw" => Some(Self::W),
            "x" | "keyx" => Some(Self::X),
            "y" | "keyy" => Some(Self::Y),
            "z" | "keyz" => Some(Self::Z),
            "0" | "digit0" => Some(Self::Digit0),
            "1" | "digit1" => Some(Self::Digit1),
            "2" | "digit2" => Some(Self::Digit2),
            "3" | "digit3" => Some(Self::Digit3),
            "4" | "digit4" => Some(Self::Digit4),
            "5" | "digit5" => Some(Self::Digit5),
            "6" | "digit6" => Some(Self::Digit6),
            "7" | "digit7" => Some(Self::Digit7),
            "8" | "digit8" => Some(Self::Digit8),
            "9" | "digit9" => Some(Self::Digit9),
            "f1" => Some(Self::F1),
            "f2" => Some(Self::F2),
            "f3" => Some(Self::F3),
            "f4" => Some(Self::F4),
            "f5" => Some(Self::F5),
            "f6" => Some(Self::F6),
            "f7" => Some(Self::F7),
            "f8" => Some(Self::F8),
            "f9" => Some(Self::F9),
            "f10" => Some(Self::F10),
            "f11" => Some(Self::F11),
            "f12" => Some(Self::F12),
            "space" | "spacebar" => Some(Self::Space),
            "tab" => Some(Self::Tab),
            "enter" | "return" => Some(Self::Enter),
            "backspace" => Some(Self::Backspace),
            "delete" => Some(Self::Delete),
            "up" | "arrowup" => Some(Self::Up),
            "down" | "arrowdown" => Some(Self::Down),
            "left" | "arrowleft" => Some(Self::Left),
            "right" | "arrowright" => Some(Self::Right),
            "minus" | "-" => Some(Self::Minus),
            "equal" | "=" => Some(Self::Equal),
            "bracketleft" | "[" => Some(Self::BracketLeft),
            "bracketright" | "]" => Some(Self::BracketRight),
            "backslash" | "\\" => Some(Self::Backslash),
            "semicolon" | ";" => Some(Self::Semicolon),
            "quote" | "'" => Some(Self::Quote),
            "comma" | "," => Some(Self::Comma),
            "period" | "." => Some(Self::Period),
            "slash" | "/" => Some(Self::Slash),
            "backquote" | "`" => Some(Self::Backquote),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParsedShortcut {
    pub control: bool,
    pub alt: bool,
    pub shift: bool,
    pub meta: bool,
    pub key: ShortcutKey,
}

impl ParsedShortcut {
    pub fn modifier_bits(self) -> u32 {
        (if self.control { 1 } else { 0 })
            | (if self.alt { 2 } else { 0 })
            | (if self.shift { 4 } else { 0 })
            | (if self.meta { 8 } else { 0 })
    }

    pub fn canonical_string(self) -> String {
        let mut parts: Vec<&'static str> = Vec::with_capacity(5);
        if self.control { parts.push("Control"); }
        if self.alt { parts.push("Alt"); }
        if self.shift { parts.push("Shift"); }
        if self.meta { parts.push("Meta"); }
        parts.push(self.key.canonical_name());
        parts.join("+")
    }
}

/// Parses a shortcut string. Returns `Ok(None)` for an empty/disabled shortcut,
/// `Ok(Some(parsed))` for a valid global shortcut, or `Err("invalid_shortcut")`.
pub fn parse_shortcut(raw: &str) -> Result<Option<ParsedShortcut>, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }

    let mut control = false;
    let mut alt = false;
    let mut shift = false;
    let mut meta = false;
    let mut key: Option<ShortcutKey> = None;

    for part in trimmed.split('+') {
        let token = part.trim();
        if token.is_empty() {
            return Err("invalid_shortcut".into());
        }
        match token.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => control = true,
            "alt" | "option" | "opt" => alt = true,
            "shift" => shift = true,
            "meta" | "cmd" | "command" | "super" | "win" => meta = true,
            _ => {
                if key.is_some() {
                    return Err("invalid_shortcut".into());
                }
                key = Some(ShortcutKey::parse(token).ok_or_else(|| "invalid_shortcut".to_string())?);
            }
        }
    }

    let key = key.ok_or_else(|| "invalid_shortcut".to_string())?;
    // Prevent hijacking ordinary typing: require Control, Alt/Option, or Meta/Command unless F1..F12.
    if !key.is_function_key() && !control && !alt && !meta {
        return Err("invalid_shortcut".into());
    }

    Ok(Some(ParsedShortcut { control, alt, shift, meta, key }))
}

/// Normalizes a shortcut string into canonical form, or `""` if cleared.
pub fn normalize_shortcut(raw: &str) -> Result<String, String> {
    match parse_shortcut(raw)? {
        Some(parsed) => Ok(parsed.canonical_string()),
        None => Ok(String::new()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_shortcut_parses_and_normalizes_cleanly() {
        let parsed = parse_shortcut(DEFAULT_QUICK_SEND_SHORTCUT).unwrap().unwrap();
        assert!(parsed.control);
        assert!(parsed.shift);
        assert!(!parsed.alt);
        assert!(!parsed.meta);
        assert_eq!(parsed.key, ShortcutKey::Space);
        assert_eq!(parsed.canonical_string(), "Control+Shift+Space");
        assert_eq!(parsed.modifier_bits(), 1 | 4);
    }

    #[test]
    fn aliases_and_order_canonicalize_consistently() {
        assert_eq!(normalize_shortcut("shift + ctrl + space").unwrap(), "Control+Shift+Space");
        assert_eq!(normalize_shortcut("Cmd+Shift+KeyR").unwrap(), "Shift+Meta+R");
        assert_eq!(normalize_shortcut("Option+Control+Digit5").unwrap(), "Control+Alt+5");
        assert_eq!(normalize_shortcut("F9").unwrap(), "F9");
        assert_eq!(normalize_shortcut("   ").unwrap(), "");
    }

    #[test]
    fn rejects_unsafe_or_malformed_shortcuts() {
        for bad in ["A", "Shift+A", "Shift+Space", "Control+Shift", "Control+A+B", "Control+Unknown", "Control++A"] {
            assert_eq!(parse_shortcut(bad).unwrap_err(), "invalid_shortcut", "expected rejection for {bad}");
        }
    }
}
