#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnlockModifier {
    Ctrl,
    CtrlShift,
    CtrlAlt,
}

impl UnlockModifier {
    pub const ALL: [Self; 3] = [Self::Ctrl, Self::CtrlShift, Self::CtrlAlt];

    pub fn label(self) -> &'static str {
        match self {
            Self::Ctrl => "Ctrl",
            Self::CtrlShift => "Ctrl + Shift",
            Self::CtrlAlt => "Ctrl + Alt",
        }
    }

    pub fn compact_label(self) -> &'static str {
        match self {
            Self::Ctrl => "Ctrl",
            Self::CtrlShift => "Ctrl+Shift",
            Self::CtrlAlt => "Ctrl+Alt",
        }
    }

    pub fn keycaps(self) -> &'static [&'static str] {
        match self {
            Self::Ctrl => &["Ctrl"],
            Self::CtrlShift => &["Ctrl", "Shift"],
            Self::CtrlAlt => &["Ctrl", "Alt"],
        }
    }

    pub fn config_str(self) -> &'static str {
        match self {
            Self::Ctrl => "ctrl",
            Self::CtrlShift => "ctrl_shift",
            Self::CtrlAlt => "ctrl_alt",
        }
    }

    pub fn from_config_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "ctrl_shift" | "ctrl+shift" => Self::CtrlShift,
            "ctrl_alt" | "ctrl+alt" => Self::CtrlAlt,
            _ => Self::Ctrl,
        }
    }

    pub fn is_satisfied(self, ctrl: bool, shift: bool, alt: bool) -> bool {
        match self {
            Self::Ctrl => ctrl && !shift && !alt,
            Self::CtrlShift => ctrl && shift && !alt,
            Self::CtrlAlt => ctrl && alt && !shift,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnlockKey {
    pub code: u16,
    pub label: &'static str,
}

pub const DEFAULT_KEY: UnlockKey = UnlockKey {
    code: 16,
    label: "Q",
};

pub const PRESET_KEYS: [UnlockKey; 4] = [
    UnlockKey {
        code: 16,
        label: "Q",
    },
    UnlockKey {
        code: 38,
        label: "L",
    },
    UnlockKey {
        code: 1,
        label: "Esc",
    },
    UnlockKey {
        code: 88,
        label: "F12",
    },
];

pub const ALL_KEYS: &[UnlockKey] = &[
    UnlockKey {
        code: 30,
        label: "A",
    },
    UnlockKey {
        code: 48,
        label: "B",
    },
    UnlockKey {
        code: 46,
        label: "C",
    },
    UnlockKey {
        code: 32,
        label: "D",
    },
    UnlockKey {
        code: 18,
        label: "E",
    },
    UnlockKey {
        code: 33,
        label: "F",
    },
    UnlockKey {
        code: 34,
        label: "G",
    },
    UnlockKey {
        code: 35,
        label: "H",
    },
    UnlockKey {
        code: 23,
        label: "I",
    },
    UnlockKey {
        code: 36,
        label: "J",
    },
    UnlockKey {
        code: 37,
        label: "K",
    },
    UnlockKey {
        code: 38,
        label: "L",
    },
    UnlockKey {
        code: 50,
        label: "M",
    },
    UnlockKey {
        code: 49,
        label: "N",
    },
    UnlockKey {
        code: 24,
        label: "O",
    },
    UnlockKey {
        code: 25,
        label: "P",
    },
    UnlockKey {
        code: 16,
        label: "Q",
    },
    UnlockKey {
        code: 19,
        label: "R",
    },
    UnlockKey {
        code: 31,
        label: "S",
    },
    UnlockKey {
        code: 20,
        label: "T",
    },
    UnlockKey {
        code: 22,
        label: "U",
    },
    UnlockKey {
        code: 47,
        label: "V",
    },
    UnlockKey {
        code: 17,
        label: "W",
    },
    UnlockKey {
        code: 45,
        label: "X",
    },
    UnlockKey {
        code: 21,
        label: "Y",
    },
    UnlockKey {
        code: 44,
        label: "Z",
    },
    UnlockKey {
        code: 1,
        label: "Esc",
    },
    UnlockKey {
        code: 59,
        label: "F1",
    },
    UnlockKey {
        code: 60,
        label: "F2",
    },
    UnlockKey {
        code: 61,
        label: "F3",
    },
    UnlockKey {
        code: 62,
        label: "F4",
    },
    UnlockKey {
        code: 63,
        label: "F5",
    },
    UnlockKey {
        code: 64,
        label: "F6",
    },
    UnlockKey {
        code: 65,
        label: "F7",
    },
    UnlockKey {
        code: 66,
        label: "F8",
    },
    UnlockKey {
        code: 67,
        label: "F9",
    },
    UnlockKey {
        code: 68,
        label: "F10",
    },
    UnlockKey {
        code: 87,
        label: "F11",
    },
    UnlockKey {
        code: 88,
        label: "F12",
    },
];

impl UnlockKey {
    pub fn from_code(code: u16) -> Self {
        ALL_KEYS
            .iter()
            .copied()
            .find(|k| k.code == code)
            .unwrap_or(DEFAULT_KEY)
    }

    pub fn from_label(label: &str) -> Option<Self> {
        let trimmed = label.trim();
        ALL_KEYS
            .iter()
            .copied()
            .find(|k| k.label.eq_ignore_ascii_case(trimmed))
    }
}

pub fn format_shortcut(modifier: UnlockModifier, key: UnlockKey) -> String {
    format!("{} + {}", modifier.label(), key.label)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn test_all_keys_unique_and_roundtrip() {
        let mut codes = HashSet::new();
        let mut labels = HashSet::new();
        for &key in ALL_KEYS {
            assert!(codes.insert(key.code), "duplicate code for {}", key.label);
            assert!(labels.insert(key.label), "duplicate label {}", key.label);
            assert_eq!(UnlockKey::from_code(key.code), key);
            assert_eq!(UnlockKey::from_label(&key.label.to_lowercase()), Some(key));
        }
        assert_eq!(UnlockKey::from_code(9999), DEFAULT_KEY);
        assert_eq!(UnlockKey::from_label("nope"), None);
    }

    #[test]
    fn test_modifier_config_and_format() {
        for &m in &UnlockModifier::ALL {
            assert_eq!(UnlockModifier::from_config_str(m.config_str()), m);
        }
        assert_eq!(
            UnlockModifier::from_config_str("unknown"),
            UnlockModifier::Ctrl
        );
        assert_eq!(
            format_shortcut(
                UnlockModifier::CtrlShift,
                UnlockKey {
                    code: 88,
                    label: "F12"
                }
            ),
            "Ctrl + Shift + F12"
        );
    }

    #[test]
    fn test_modifier_is_satisfied() {
        assert!(UnlockModifier::Ctrl.is_satisfied(true, false, false));
        assert!(!UnlockModifier::Ctrl.is_satisfied(true, true, false));
        assert!(!UnlockModifier::Ctrl.is_satisfied(true, false, true));

        assert!(UnlockModifier::CtrlShift.is_satisfied(true, true, false));
        assert!(!UnlockModifier::CtrlShift.is_satisfied(true, false, false));
        assert!(!UnlockModifier::CtrlShift.is_satisfied(true, true, true));

        assert!(UnlockModifier::CtrlAlt.is_satisfied(true, false, true));
        assert!(!UnlockModifier::CtrlAlt.is_satisfied(true, false, false));
        assert!(!UnlockModifier::CtrlAlt.is_satisfied(true, true, true));
    }
}
