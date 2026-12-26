use std::thread;

use crossbeam_channel::Sender;
use eframe::egui;
use ksni::blocking::{Handle, TrayMethods};
use ksni::menu::{MenuItem, StandardItem};
use ksni::{Icon, ToolTip, Tray};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayCommand {
    ToggleLock,
    ShowWindow,
    Quit,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraySnapshot {
    pub locked: bool,
    pub device_name: Option<String>,
    pub shortcut_label: String,
    pub can_lock: bool,
}

pub struct LockerTray {
    snapshot: TraySnapshot,
    idle_icon: Icon,
    locked_icon: Icon,
    cmd_tx: Sender<TrayCommand>,
    ctx: egui::Context,
}

pub fn rgba_to_argb_icon(rgba: &[u8], width: u32, height: u32) -> Icon {
    let mut data = rgba.to_vec();
    for pixel in data.as_chunks_mut::<4>().0 {
        pixel.rotate_right(1); // RGBA -> ARGB
    }
    Icon {
        width: width as i32,
        height: height as i32,
        data,
    }
}

fn build_tray_icons() -> (Icon, Icon) {
    let size = 32u32;
    let base = image::load_from_memory(include_bytes!("icon.png"))
        .expect("Failed to decode embedded icon.png")
        .into_rgba8();
    let resized = image::imageops::resize(&base, size, size, image::imageops::FilterType::Lanczos3);

    let idle_icon = rgba_to_argb_icon(resized.as_raw(), size, size);

    // Add a crisp crimson dot in the bottom-right corner for locked state.
    let mut locked_img = resized;
    let cx = 24.5_f32;
    let cy = 24.5_f32;
    for y in 16..size {
        for x in 16..size {
            let dx = x as f32 - cx;
            let dy = y as f32 - cy;
            let dist = (dx * dx + dy * dy).sqrt();
            if dist <= 5.2 {
                locked_img.put_pixel(x, y, image::Rgba([239, 68, 68, 255]));
            } else if dist <= 6.8 {
                locked_img.put_pixel(x, y, image::Rgba([15, 18, 24, 255]));
            }
        }
    }
    let locked_icon = rgba_to_argb_icon(locked_img.as_raw(), size, size);

    (idle_icon, locked_icon)
}

impl Tray for LockerTray {
    fn id(&self) -> String {
        env!("CARGO_PKG_NAME").to_string()
    }

    fn title(&self) -> String {
        if self.snapshot.locked {
            "Keyboard Locker — Locked".to_string()
        } else {
            "Keyboard Locker".to_string()
        }
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        if self.snapshot.locked {
            vec![self.locked_icon.clone()]
        } else {
            vec![self.idle_icon.clone()]
        }
    }

    fn tool_tip(&self) -> ToolTip {
        let description = if self.snapshot.locked {
            let name = self.snapshot.device_name.as_deref().unwrap_or("Keyboard");
            format!(
                "Locked: {name}\nPress {} to unlock",
                self.snapshot.shortcut_label
            )
        } else if let Some(name) = &self.snapshot.device_name {
            format!(
                "Ready: {name}\nUnlock shortcut: {}",
                self.snapshot.shortcut_label
            )
        } else {
            "No keyboard selected".to_string()
        };

        ToolTip {
            title: self.title(),
            description,
            ..Default::default()
        }
    }

    fn activate(&mut self, _x: i32, _y: i32, _xdg_token: Option<String>) {
        let _ = self.cmd_tx.send(TrayCommand::ShowWindow);
        self.ctx.request_repaint();
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let status_label = if self.snapshot.locked {
            let name = self.snapshot.device_name.as_deref().unwrap_or("Keyboard");
            format!("Locked: {name}")
        } else {
            "Ready".to_string()
        };

        let toggle_label = if self.snapshot.locked {
            "Unlock Keyboard"
        } else {
            "Lock Keyboard"
        };
        let toggle_enabled = self.snapshot.locked || self.snapshot.can_lock;

        vec![
            StandardItem {
                label: status_label,
                enabled: false,
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: toggle_label.to_string(),
                enabled: toggle_enabled,
                activate: Box::new(|this: &mut Self, _| {
                    let _ = this.cmd_tx.send(TrayCommand::ToggleLock);
                    this.ctx.request_repaint();
                }),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: "Show Window".to_string(),
                activate: Box::new(|this: &mut Self, _| {
                    let _ = this.cmd_tx.send(TrayCommand::ShowWindow);
                    this.ctx.request_repaint();
                }),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: "Quit".to_string(),
                activate: Box::new(|this: &mut Self, _| {
                    let _ = this.cmd_tx.send(TrayCommand::Quit);
                    this.ctx.request_repaint();
                }),
                ..Default::default()
            }
            .into(),
        ]
    }
}

pub fn spawn_tray(
    snapshot: TraySnapshot,
    cmd_tx: Sender<TrayCommand>,
    ctx: egui::Context,
) -> Option<Handle<LockerTray>> {
    let (idle_icon, locked_icon) = build_tray_icons();
    let tray = LockerTray {
        snapshot,
        idle_icon,
        locked_icon,
        cmd_tx,
        ctx,
    };
    match tray.spawn() {
        Ok(handle) => Some(handle),
        Err(e) => {
            eprintln!("System tray unavailable: {e}");
            None
        }
    }
}

pub fn update_tray(handle: &Option<Handle<LockerTray>>, snapshot: TraySnapshot) {
    if let Some(h) = handle {
        let _ = h.update(move |tray| {
            tray.snapshot = snapshot;
        });
    }
}

pub fn send_notification(enabled: bool, summary: &str, body: &str) {
    if !enabled {
        return;
    }
    let summary = summary.to_string();
    let body = body.to_string();
    thread::spawn(move || {
        let _ = notify_rust::Notification::new()
            .appname("Keyboard Locker")
            .summary(&summary)
            .body(&body)
            .icon("keyboard-locker")
            .timeout(notify_rust::Timeout::Milliseconds(4000))
            .show();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_rgba_to_argb_icon() {
        let rgba = [10u8, 20, 30, 255, 1, 2, 3, 128];
        let icon = rgba_to_argb_icon(&rgba, 2, 1);
        assert_eq!(icon.width, 2);
        assert_eq!(icon.height, 1);
        assert_eq!(icon.data, vec![255, 10, 20, 30, 128, 1, 2, 3]);
    }
}
