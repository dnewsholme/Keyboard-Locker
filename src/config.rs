use std::fs;
use std::path::PathBuf;

use crate::keys::{DEFAULT_KEY, UnlockKey, UnlockModifier};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppConfig {
    pub selected_device_name: Option<String>,
    pub selected_device_path: Option<PathBuf>,
    pub unlock_modifier: UnlockModifier,
    pub unlock_key: UnlockKey,
    pub auto_unlock_secs: Option<u64>,
    pub notifications_enabled: bool,
    pub hide_virtual_duplicates: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            selected_device_name: None,
            selected_device_path: None,
            unlock_modifier: UnlockModifier::Ctrl,
            unlock_key: DEFAULT_KEY,
            auto_unlock_secs: None,
            notifications_enabled: true,
            hide_virtual_duplicates: true,
        }
    }
}

pub fn config_path() -> Option<PathBuf> {
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME")
        && !xdg.trim().is_empty()
    {
        return Some(
            PathBuf::from(xdg)
                .join("keyboard-locker")
                .join("config.conf"),
        );
    }
    let home = std::env::var("HOME").ok()?;
    if home.trim().is_empty() {
        return None;
    }
    Some(
        PathBuf::from(home)
            .join(".config")
            .join("keyboard-locker")
            .join("config.conf"),
    )
}

impl AppConfig {
    pub fn serialize(&self) -> String {
        let mut lines = Vec::new();
        if let Some(name) = &self.selected_device_name {
            lines.push(format!("selected_device_name = {name}"));
        }
        if let Some(path) = &self.selected_device_path {
            lines.push(format!("selected_device_path = {}", path.display()));
        }
        lines.push(format!(
            "unlock_modifier = {}",
            self.unlock_modifier.config_str()
        ));
        lines.push(format!("unlock_key = {}", self.unlock_key.label));
        let auto_str = self
            .auto_unlock_secs
            .map(|s| s.to_string())
            .unwrap_or_else(|| "off".to_string());
        lines.push(format!("auto_unlock_secs = {auto_str}"));
        lines.push(format!(
            "notifications_enabled = {}",
            self.notifications_enabled
        ));
        lines.push(format!(
            "hide_virtual_duplicates = {}",
            self.hide_virtual_duplicates
        ));
        lines.join("\n") + "\n"
    }

    pub fn parse(content: &str) -> Self {
        let mut cfg = Self::default();
        for raw_line in content.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let key = key.trim();
            let value = value.trim();
            match key {
                "selected_device_name" if !value.is_empty() => {
                    cfg.selected_device_name = Some(value.to_string());
                }
                "selected_device_path" if !value.is_empty() => {
                    cfg.selected_device_path = Some(PathBuf::from(value));
                }
                "unlock_modifier" => {
                    cfg.unlock_modifier = UnlockModifier::from_config_str(value);
                }
                "unlock_key" => {
                    if let Some(k) = UnlockKey::from_label(value) {
                        cfg.unlock_key = k;
                    }
                }
                "auto_unlock_secs" => {
                    if value.eq_ignore_ascii_case("off") || value == "0" || value.is_empty() {
                        cfg.auto_unlock_secs = None;
                    } else if let Ok(secs) = value.parse::<u64>() {
                        cfg.auto_unlock_secs = Some(secs);
                    }
                }
                "notifications_enabled" => {
                    if let Ok(b) = value.parse::<bool>() {
                        cfg.notifications_enabled = b;
                    }
                }
                "hide_virtual_duplicates" => {
                    if let Ok(b) = value.parse::<bool>() {
                        cfg.hide_virtual_duplicates = b;
                    }
                }
                _ => {}
            }
        }
        cfg
    }

    pub fn load() -> Self {
        let Some(path) = config_path() else {
            return Self::default();
        };
        match fs::read_to_string(&path) {
            Ok(content) => Self::parse(&content),
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self) {
        let Some(path) = config_path() else {
            return;
        };
        if let Some(parent) = path.parent()
            && let Err(e) = fs::create_dir_all(parent)
        {
            eprintln!("Failed to create config directory: {e}");
            return;
        }
        if let Err(e) = fs::write(&path, self.serialize()) {
            eprintln!("Failed to save config: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_config_roundtrip() {
        let cfg = AppConfig {
            selected_device_name: Some("DELL Technologies Keyboard".to_string()),
            selected_device_path: Some(PathBuf::from("/dev/input/event8")),
            unlock_modifier: UnlockModifier::CtrlShift,
            unlock_key: UnlockKey {
                code: 88,
                label: "F12",
            },
            auto_unlock_secs: Some(900),
            notifications_enabled: false,
            hide_virtual_duplicates: false,
        };

        let serialized = cfg.serialize();
        let parsed = AppConfig::parse(&serialized);
        assert_eq!(parsed, cfg);
    }

    #[test]
    fn test_config_resilient_to_malformed_lines() {
        let raw = "
# Comment line
garbage without equals
unlock_modifier = invalid
unlock_key = NOPE
auto_unlock_secs = notanumber
notifications_enabled = maybe
unknown_key = foo
";
        let parsed = AppConfig::parse(raw);
        assert_eq!(parsed, AppConfig::default());
    }
}
