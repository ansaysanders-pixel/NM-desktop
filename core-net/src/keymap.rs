//! Modifier-key mapping and system shortcut helpers for remote input.
//!
//! Applied on the viewer side before sending `KEYS` control messages, so the
//! host needs no changes. Strategies cover a Mac keyboard driving a Windows
//! desktop, which is the common cross-platform case.

use anyhow::{bail, Result};

pub const SCAN_LCTRL: u16 = 0x1D;
pub const SCAN_LALT: u16 = 0x38;
pub const SCAN_LSHIFT: u16 = 0x2A;
pub const SCAN_LWIN: u16 = 0x5B;
pub const SCAN_RWIN: u16 = 0x5C;
pub const SCAN_DELETE: u16 = 0x53;
pub const SCAN_TAB: u16 = 0x0F;
pub const SCAN_ESCAPE: u16 = 0x01;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Strategy {
    /// Command maps to Ctrl only for common editing shortcuts; otherwise passthrough.
    #[default]
    Smart,
    /// Every key is sent unchanged.
    Strict,
    /// Command and Ctrl are fully swapped.
    Swap,
}

impl Strategy {
    pub fn from_env() -> Self {
        match std::env::var("NMDESK_KEYMAP").as_deref() {
            Ok("strict") => Self::Strict,
            Ok("swap") => Self::Swap,
            _ => Self::Smart,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Smart => "智能混合",
            Self::Strict => "严格直通",
            Self::Swap => "全互换",
        }
    }
    pub fn next(self) -> Self {
        match self {
            Self::Smart => Self::Strict,
            Self::Strict => Self::Swap,
            Self::Swap => Self::Smart,
        }
    }
}

/// Remap a scan code for the target desktop. `extended` marks the Win/AltGr
/// (E0-prefixed) variants; the returned tuple keeps that flag consistent.
pub fn remap(scan: u16, extended: bool, strategy: Strategy) -> (u16, bool) {
    match strategy {
        Strategy::Strict => (scan, extended),
        Strategy::Swap => match scan {
            SCAN_LWIN | SCAN_RWIN => (SCAN_LCTRL, false),
            SCAN_LCTRL => (SCAN_LWIN, true),
            _ => (scan, extended),
        },
        Strategy::Smart => match scan {
            // Cmd -> Ctrl so copy/paste/undo work naturally on a Mac keyboard.
            SCAN_LWIN | SCAN_RWIN => (SCAN_LCTRL, false),
            _ => (scan, extended),
        },
    }
}

/// One key event in a composed shortcut: (scan, extended, pressed).
pub type KeyStep = (u16, bool, bool);

fn chord(steps: &[(u16, bool)]) -> Vec<KeyStep> {
    let mut events = Vec::with_capacity(steps.len() * 2);
    for &(scan, extended) in steps { events.push((scan, extended, true)); }
    for &(scan, extended) in steps.iter().rev() { events.push((scan, extended, false)); }
    events
}

/// Named host shortcuts a viewer may request.
pub fn shortcut(name: &str) -> Result<Vec<KeyStep>> {
    let events = match name {
        "ctrl-alt-del" => chord(&[(SCAN_LCTRL, false), (SCAN_LALT, false), (SCAN_DELETE, true)]),
        "alt-tab" => chord(&[(SCAN_LALT, false), (SCAN_TAB, false)]),
        "win" => chord(&[(SCAN_LWIN, true)]),
        "escape" => chord(&[(SCAN_ESCAPE, false)]),
        _ => bail!("unsupported shortcut"),
    };
    Ok(events)
}

/// Encode shortcut steps as `KEYS` control messages understood by the host.
pub fn encode_keys(steps: &[KeyStep]) -> Vec<Vec<u8>> {
    steps.iter().map(|&(scan, extended, down)| {
        let mut message = b"KEYS".to_vec();
        message.extend_from_slice(&scan.to_be_bytes());
        message.push(u8::from(extended) | (u8::from(down) << 1));
        message
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strategies_remap_modifiers() {
        assert_eq!(remap(SCAN_LWIN, true, Strategy::Strict), (SCAN_LWIN, true));
        assert_eq!(remap(SCAN_LWIN, true, Strategy::Smart), (SCAN_LCTRL, false));
        assert_eq!(remap(SCAN_LCTRL, false, Strategy::Swap), (SCAN_LWIN, true));
        assert_eq!(remap(SCAN_LSHIFT, false, Strategy::Smart), (SCAN_LSHIFT, false));
    }

    #[test]
    fn shortcuts_encode_as_key_messages() -> Result<()> {
        let steps = shortcut("ctrl-alt-del")?;
        assert_eq!(steps.len(), 6);
        assert!(steps.iter().take(3).all(|s| s.2));
        assert!(steps.iter().skip(3).all(|s| !s.2));
        let messages = encode_keys(&steps);
        assert_eq!(messages.len(), 6);
        assert_eq!(&messages[0][..4], b"KEYS");
        assert!(shortcut("nope").is_err());
        Ok(())
    }

    #[test]
    fn strategy_cycles_and_labels() {
        assert_eq!(Strategy::Smart.next(), Strategy::Strict);
        assert_eq!(Strategy::Swap.next(), Strategy::Smart);
        assert_eq!(Strategy::Strict.label(), "严格直通");
    }
}
