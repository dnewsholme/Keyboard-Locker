use std::collections::HashSet;
use std::path::{Path, PathBuf};

use evdev::{BusType, Key, RelativeAxisType};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DeviceConnection {
    Usb,
    Bluetooth,
    Internal,
    Other,
    Virtual,
}

impl DeviceConnection {
    pub fn badge(self) -> &'static str {
        match self {
            Self::Usb => "USB",
            Self::Bluetooth => "BT",
            Self::Internal => "Internal",
            Self::Other => "HID",
            Self::Virtual => "Virtual",
        }
    }

    pub fn is_virtual(self) -> bool {
        self == Self::Virtual
    }
}

#[derive(Debug, PartialEq, Eq, Clone)]
pub struct InputDevice {
    pub name: String,
    pub path: PathBuf,
    pub connection: DeviceConnection,
}

#[derive(Debug, Clone, Copy)]
pub struct DeviceCapabilities<'a> {
    pub name: &'a str,
    pub has_keyboard_keys: bool,
    pub has_mouse_buttons: bool,
    pub has_rel_xy: bool,
}

pub fn is_keyboard_device(caps: DeviceCapabilities<'_>) -> bool {
    if !caps.has_keyboard_keys {
        return false;
    }
    if caps.has_mouse_buttons || caps.has_rel_xy {
        return false;
    }
    let lower = caps.name.to_ascii_lowercase();
    !(lower.contains("mouse") && !lower.contains("keyboard") && !lower.contains("kbd"))
}

pub fn classify_connection(bus_type: BusType, physical_path: Option<&str>) -> DeviceConnection {
    let has_phys = physical_path.is_some_and(|p| !p.trim().is_empty());
    if bus_type == BusType::BUS_VIRTUAL || !has_phys {
        return DeviceConnection::Virtual;
    }
    match bus_type {
        BusType::BUS_USB => DeviceConnection::Usb,
        BusType::BUS_BLUETOOTH => DeviceConnection::Bluetooth,
        BusType::BUS_I8042
        | BusType::BUS_ADB
        | BusType::BUS_HOST
        | BusType::BUS_SPI
        | BusType::BUS_I2C => DeviceConnection::Internal,
        _ => DeviceConnection::Other,
    }
}

pub fn scan_devices() -> Vec<InputDevice> {
    let mut devices = Vec::new();
    for (path, dev) in evdev::enumerate() {
        let name = dev.name().unwrap_or("Unknown Keyboard");
        let keys = dev.supported_keys();
        let rel_axes = dev.supported_relative_axes();

        let has_keyboard_keys = keys.is_some_and(|k| {
            k.contains(Key::KEY_A)
                && k.contains(Key::KEY_Q)
                && k.contains(Key::KEY_Z)
                && k.contains(Key::KEY_ENTER)
                && k.contains(Key::KEY_SPACE)
                && k.contains(Key::KEY_LEFTCTRL)
        });
        let has_mouse_buttons =
            keys.is_some_and(|k| k.contains(Key::BTN_LEFT) || k.contains(Key::BTN_RIGHT));
        let has_rel_xy = rel_axes.is_some_and(|r| {
            r.contains(RelativeAxisType::REL_X) && r.contains(RelativeAxisType::REL_Y)
        });

        let caps = DeviceCapabilities {
            name,
            has_keyboard_keys,
            has_mouse_buttons,
            has_rel_xy,
        };

        if is_keyboard_device(caps) {
            let connection = classify_connection(dev.input_id().bus_type(), dev.physical_path());
            devices.push(InputDevice {
                name: name.to_string(),
                path,
                connection,
            });
        }
    }

    devices.sort_by(|a, b| {
        a.connection
            .is_virtual()
            .cmp(&b.connection.is_virtual())
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.path.cmp(&b.path))
    });
    devices
}

pub fn filter_visible_devices(
    all: &[InputDevice],
    hide_virtual_duplicates: bool,
    preferred_path: Option<&Path>,
    busy_paths: &HashSet<PathBuf>,
) -> Vec<InputDevice> {
    if !hide_virtual_duplicates {
        return all.to_vec();
    }

    let available_physical_names: HashSet<String> = all
        .iter()
        .filter(|d| !d.connection.is_virtual() && !busy_paths.contains(&d.path))
        .map(|d| d.name.to_ascii_lowercase())
        .collect();

    let available_virtual_names: HashSet<String> = all
        .iter()
        .filter(|d| d.connection.is_virtual() && !busy_paths.contains(&d.path))
        .map(|d| d.name.to_ascii_lowercase())
        .collect();

    all.iter()
        .filter(|d| {
            let lower_name = d.name.to_ascii_lowercase();
            if d.connection.is_virtual() {
                preferred_path == Some(d.path.as_path())
                    || !available_physical_names.contains(&lower_name)
            } else {
                !(busy_paths.contains(&d.path) && available_virtual_names.contains(&lower_name))
            }
        })
        .cloned()
        .collect()
}

pub fn build_lock_candidates(
    selected: &Path,
    all: &[InputDevice],
    busy_paths: &HashSet<PathBuf>,
) -> Vec<PathBuf> {
    let mut candidates = vec![selected.to_path_buf()];

    let Some(target_name) = all
        .iter()
        .find(|d| d.path.as_path() == selected)
        .map(|d| d.name.to_ascii_lowercase())
    else {
        return candidates;
    };

    let mut non_busy_siblings = Vec::new();
    let mut busy_siblings = Vec::new();

    for dev in all {
        if dev.path.as_path() == selected {
            continue;
        }
        if dev.name.to_ascii_lowercase() != target_name {
            continue;
        }
        if busy_paths.contains(&dev.path) {
            busy_siblings.push(dev.path.clone());
        } else {
            non_busy_siblings.push(dev.path.clone());
        }
    }

    candidates.extend(non_busy_siblings);
    candidates.extend(busy_siblings);
    candidates
}

pub fn hidden_virtual_count(all: &[InputDevice], visible: &[InputDevice]) -> usize {
    all.len().saturating_sub(visible.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_classify_connection() {
        assert_eq!(
            classify_connection(BusType::BUS_USB, Some("usb-0000:00:14.0-10/input0")),
            DeviceConnection::Usb
        );
        assert_eq!(
            classify_connection(BusType::BUS_I8042, Some("isa0060/serio0/input0")),
            DeviceConnection::Internal
        );
        assert_eq!(
            classify_connection(BusType::BUS_BLUETOOTH, Some("00:11:22:33:44:55")),
            DeviceConnection::Bluetooth
        );
        assert_eq!(
            classify_connection(BusType::BUS_USB, None),
            DeviceConnection::Virtual
        );
        assert_eq!(
            classify_connection(BusType::BUS_I8042, Some("")),
            DeviceConnection::Virtual
        );
        assert_eq!(
            classify_connection(BusType::BUS_VIRTUAL, Some("vinput/0")),
            DeviceConnection::Virtual
        );
    }

    #[test]
    fn test_is_keyboard_device() {
        assert!(is_keyboard_device(DeviceCapabilities {
            name: "AT Translated Set 2 keyboard",
            has_keyboard_keys: true,
            has_mouse_buttons: false,
            has_rel_xy: false,
        }));
        assert!(is_keyboard_device(DeviceCapabilities {
            name: "DELL Technologies Keyboard",
            has_keyboard_keys: true,
            has_mouse_buttons: false,
            has_rel_xy: false,
        }));
        assert!(!is_keyboard_device(DeviceCapabilities {
            name: "Logitech X2 SUPERSTRIKE",
            has_keyboard_keys: true,
            has_mouse_buttons: true,
            has_rel_xy: true,
        }));
        assert!(!is_keyboard_device(DeviceCapabilities {
            name: "Gaming Mouse",
            has_keyboard_keys: true,
            has_mouse_buttons: false,
            has_rel_xy: false,
        }));
        assert!(is_keyboard_device(DeviceCapabilities {
            name: "2.4G Keyboard Mouse",
            has_keyboard_keys: true,
            has_mouse_buttons: false,
            has_rel_xy: false,
        }));
        assert!(!is_keyboard_device(DeviceCapabilities {
            name: "Synaptics TM3394-001",
            has_keyboard_keys: false,
            has_mouse_buttons: true,
            has_rel_xy: false,
        }));
    }

    #[test]
    fn test_filter_visible_devices() {
        let all = vec![
            InputDevice {
                name: "DELL Technologies Keyboard".to_string(),
                path: PathBuf::from("/dev/input/event8"),
                connection: DeviceConnection::Usb,
            },
            InputDevice {
                name: "DELL Technologies Keyboard".to_string(),
                path: PathBuf::from("/dev/input/event261"),
                connection: DeviceConnection::Virtual,
            },
            InputDevice {
                name: "Standalone Virtual Keyboard".to_string(),
                path: PathBuf::from("/dev/input/event99"),
                connection: DeviceConnection::Virtual,
            },
        ];

        let no_busy = HashSet::new();
        let filtered = filter_visible_devices(&all, true, None, &no_busy);
        assert_eq!(filtered.len(), 2);
        assert_eq!(filtered[0].path, PathBuf::from("/dev/input/event8"));
        assert_eq!(filtered[1].path, PathBuf::from("/dev/input/event99"));
        assert_eq!(hidden_virtual_count(&all, &filtered), 1);

        let unfiltered = filter_visible_devices(&all, false, None, &no_busy);
        assert_eq!(unfiltered.len(), 3);
        assert_eq!(hidden_virtual_count(&all, &unfiltered), 0);
    }

    #[test]
    fn test_filter_visible_devices_busy_physical_promotes_virtual() {
        let all = vec![
            InputDevice {
                name: "DELL Technologies Keyboard".to_string(),
                path: PathBuf::from("/dev/input/event8"),
                connection: DeviceConnection::Usb,
            },
            InputDevice {
                name: "DELL Technologies Keyboard".to_string(),
                path: PathBuf::from("/dev/input/event261"),
                connection: DeviceConnection::Virtual,
            },
        ];

        let mut busy = HashSet::new();
        busy.insert(PathBuf::from("/dev/input/event8"));

        let promoted = filter_visible_devices(&all, true, None, &busy);
        assert_eq!(promoted.len(), 1);
        assert_eq!(promoted[0].path, PathBuf::from("/dev/input/event261"));

        let no_busy = HashSet::new();
        let preferred_virtual =
            filter_visible_devices(&all, true, Some(Path::new("/dev/input/event261")), &no_busy);
        assert_eq!(preferred_virtual.len(), 2);
    }

    #[test]
    fn test_build_lock_candidates() {
        let all = vec![
            InputDevice {
                name: "DELL Technologies Keyboard".to_string(),
                path: PathBuf::from("/dev/input/event8"),
                connection: DeviceConnection::Usb,
            },
            InputDevice {
                name: "AT Translated Set 2 keyboard".to_string(),
                path: PathBuf::from("/dev/input/event3"),
                connection: DeviceConnection::Internal,
            },
            InputDevice {
                name: "DELL Technologies Keyboard".to_string(),
                path: PathBuf::from("/dev/input/event261"),
                connection: DeviceConnection::Virtual,
            },
        ];

        let candidates =
            build_lock_candidates(Path::new("/dev/input/event8"), &all, &HashSet::new());
        assert_eq!(
            candidates,
            vec![
                PathBuf::from("/dev/input/event8"),
                PathBuf::from("/dev/input/event261"),
            ]
        );
    }
}
