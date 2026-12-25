mod ui;

use std::os::unix::io::AsRawFd;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, unbounded};
use eframe::egui;
use evdev::{Device, Key, RelativeAxisType};

#[derive(Debug, PartialEq, Eq, Clone)]
pub struct InputDevice {
    pub name: String,
    pub path: PathBuf,
}

#[derive(PartialEq, Clone)]
pub struct AppState {
    pub status: Status,
    pub unlock_key_code: u16, // The raw evdev code (Default 16 = KEY_Q)
    pub unlock_key_name: String,
    pub devices: Vec<InputDevice>,
    pub selected_device: Option<PathBuf>,
    pub error_msg: Option<String>,
    pub locked_since: Option<Instant>,
    pub blocked_key_count: u64,
}

#[derive(PartialEq, Eq, Clone)]
pub enum Status {
    Idle,
    Locked,
}

struct KeyLockApp {
    state: Arc<Mutex<AppState>>,
    unlock_tx: Option<Sender<()>>,
    app_icon: egui::TextureHandle,
    copied_at: Option<Instant>,
}

impl KeyLockApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        ui::configure_style(&cc.egui_ctx);

        let app_icon = load_icon_texture(&cc.egui_ctx);

        let initial_devices = scan_devices();
        let mut initial_state = AppState {
            status: Status::Idle,
            unlock_key_code: 16, // KEY_Q
            unlock_key_name: "Q".to_string(),
            devices: Vec::new(),
            selected_device: None,
            error_msg: None,
            locked_since: None,
            blocked_key_count: 0,
        };
        sync_selected_device(&mut initial_state, initial_devices);

        let state = Arc::new(Mutex::new(initial_state));
        let thread_state = Arc::clone(&state);
        let thread_ctx = cc.egui_ctx.clone();

        thread::spawn(move || {
            loop {
                thread::sleep(Duration::from_secs(2));
                let devices = scan_devices();
                let changed = {
                    let mut s = thread_state.lock().unwrap();
                    sync_selected_device(&mut s, devices)
                };
                if changed {
                    thread_ctx.request_repaint();
                }
            }
        });

        Self {
            state,
            unlock_tx: None,
            app_icon,
            copied_at: None,
        }
    }
}

pub fn sync_selected_device(state: &mut AppState, devices: Vec<InputDevice>) -> bool {
    let devices_changed = state.devices != devices;
    state.devices = devices;

    let prev_selected = state.selected_device.clone();
    let still_present = state
        .selected_device
        .as_ref()
        .is_some_and(|sel| state.devices.iter().any(|d| &d.path == sel));

    if !still_present {
        state.selected_device = state.devices.first().map(|d| d.path.clone());
    }

    devices_changed || prev_selected != state.selected_device
}

fn lock_worker(path: PathBuf, rx: Receiver<()>, state: Arc<Mutex<AppState>>, ctx: egui::Context) {
    let mut device = match Device::open(&path) {
        Ok(d) => d,
        Err(e) => {
            let mut s = state.lock().unwrap();
            s.error_msg = Some(format!("Failed to open device: {e}"));
            s.status = Status::Idle;
            s.locked_since = None;
            drop(s);
            ctx.request_repaint();
            return;
        }
    };

    println!(
        "Attempting to grab device: {}",
        device.name().unwrap_or("Unknown")
    );
    if let Err(e) = device.grab() {
        eprintln!("Failed to grab device: {e}");
        let mut s = state.lock().unwrap();
        s.error_msg = Some(format!("Lock failed: {e}"));
        s.status = Status::Idle;
        s.locked_since = None;
        drop(s);
        ctx.request_repaint();
        return;
    }
    println!("Device grabbed successfully");

    // Set non-blocking to allow polling rx and device
    set_nonblocking(device.as_raw_fd());

    let target_code = state.lock().unwrap().unlock_key_code;
    let mut ctrl_pressed = false;

    loop {
        // Check for unlock signal from UI
        if rx.try_recv().is_ok() {
            break;
        }

        let mut should_unlock = false;
        let mut blocked_in_batch: u64 = 0;

        match device.fetch_events() {
            Ok(events) => {
                for event in events {
                    if let evdev::InputEventKind::Key(key) = event.kind() {
                        let is_down = event.value() != 0;

                        if key == Key::KEY_LEFTCTRL || key == Key::KEY_RIGHTCTRL {
                            ctrl_pressed = is_down;
                        }

                        if key.code() == target_code && is_down && ctrl_pressed {
                            should_unlock = true;
                            break;
                        }

                        // Count fresh key presses (value == 1), ignoring repeats (2) and releases (0)
                        if event.value() == 1 {
                            blocked_in_batch += 1;
                        }
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
            Err(e) => {
                eprintln!("Error reading events: {e}");
                let mut s = state.lock().unwrap();
                s.error_msg = Some(format!("Device disconnected: {e}"));
                s.status = Status::Idle;
                s.locked_since = None;
                drop(s);
                ctx.request_repaint();
                return;
            }
        }

        if blocked_in_batch > 0 && !should_unlock {
            state.lock().unwrap().blocked_key_count += blocked_in_batch;
            ctx.request_repaint();
        }

        if should_unlock {
            let _ = device.ungrab();
            let mut s = state.lock().unwrap();
            s.status = Status::Idle;
            s.locked_since = None;
            drop(s);
            ctx.request_repaint();
            return;
        }

        thread::sleep(Duration::from_millis(10));
    }

    let _ = device.ungrab();
    let mut s = state.lock().unwrap();
    s.status = Status::Idle;
    s.locked_since = None;
    drop(s);
    ctx.request_repaint();
}

#[derive(Debug, Clone, Copy)]
struct DeviceCapabilities<'a> {
    name: &'a str,
    has_keyboard_keys: bool,
    has_mouse_buttons: bool,
    has_rel_xy: bool,
}

fn is_keyboard_device(caps: DeviceCapabilities<'_>) -> bool {
    if !caps.has_keyboard_keys {
        return false;
    }
    if caps.has_mouse_buttons || caps.has_rel_xy {
        return false;
    }
    let lower = caps.name.to_ascii_lowercase();
    if lower.contains("mouse") && !lower.contains("keyboard") && !lower.contains("kbd") {
        return false;
    }
    true
}

fn scan_devices() -> Vec<InputDevice> {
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
            devices.push(InputDevice {
                name: name.to_string(),
                path,
            });
        }
    }
    devices.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.path.cmp(&b.path))
    });
    devices
}

fn set_nonblocking(fd: std::os::unix::io::RawFd) {
    unsafe {
        let flags = libc::fcntl(fd, libc::F_GETFL);
        libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK);
    }
}

impl eframe::App for KeyLockApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let action = {
            let mut state = self.state.lock().unwrap();

            // Clean up unlock channel if worker finished on its own
            if state.status == Status::Idle && self.unlock_tx.is_some() {
                self.unlock_tx = None;
            }

            ui::render_ui(ctx, &mut state, &self.app_icon, self.copied_at)
        };

        if let Some(action) = action {
            match action {
                ui::UiAction::RefreshDevices => {
                    let devices = scan_devices();
                    let mut state = self.state.lock().unwrap();
                    sync_selected_device(&mut state, devices);
                }
                ui::UiAction::Lock(path) => {
                    {
                        let mut state = self.state.lock().unwrap();
                        state.status = Status::Locked;
                        state.error_msg = None;
                        state.locked_since = Some(Instant::now());
                        state.blocked_key_count = 0;
                    }

                    let (tx, rx) = unbounded::<()>();
                    self.unlock_tx = Some(tx);

                    let thread_state = Arc::clone(&self.state);
                    let thread_ctx = ctx.clone();
                    thread::spawn(move || lock_worker(path, rx, thread_state, thread_ctx));
                }
                ui::UiAction::Unlock => {
                    if let Some(tx) = &self.unlock_tx {
                        let _ = tx.send(());
                    }
                }
                ui::UiAction::CopiedCommand => {
                    self.copied_at = Some(Instant::now());
                }
            }
        }

        // Only repaint periodically when locked (live timer / pulsing badge)
        // or while the "Copied!" feedback toast is visible.
        let is_locked = self.state.lock().unwrap().status == Status::Locked;
        let show_copied_toast = self
            .copied_at
            .map(|t| t.elapsed() < ui::COPIED_TOAST_DURATION)
            .unwrap_or(false);

        if is_locked || show_copied_toast {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }
}

pub fn get_code_from_char(c: char) -> u16 {
    match c.to_ascii_uppercase() {
        'Q' => 16,
        'W' => 17,
        'E' => 18,
        'R' => 19,
        'T' => 20,
        'Y' => 21,
        'U' => 22,
        'I' => 23,
        'O' => 24,
        'P' => 25,
        'A' => 30,
        'S' => 31,
        'D' => 32,
        'F' => 33,
        'G' => 34,
        'H' => 35,
        'J' => 36,
        'K' => 37,
        'L' => 38,
        'Z' => 44,
        'X' => 45,
        'C' => 46,
        'V' => 47,
        'B' => 48,
        'N' => 49,
        'M' => 50,
        _ => 16,
    }
}

pub fn get_char_from_code(code: u16) -> char {
    match code {
        16 => 'Q',
        17 => 'W',
        18 => 'E',
        19 => 'R',
        20 => 'T',
        21 => 'Y',
        22 => 'U',
        23 => 'I',
        24 => 'O',
        25 => 'P',
        30 => 'A',
        31 => 'S',
        32 => 'D',
        33 => 'F',
        34 => 'G',
        35 => 'H',
        36 => 'J',
        37 => 'K',
        38 => 'L',
        44 => 'Z',
        45 => 'X',
        46 => 'C',
        47 => 'V',
        48 => 'B',
        49 => 'N',
        50 => 'M',
        _ => 'Q',
    }
}

pub fn normalize_unlock_key(input: &str) -> Option<(String, u16)> {
    let ch = input.chars().find(|c| c.is_ascii_alphabetic())?;
    let upper = ch.to_ascii_uppercase();
    Some((upper.to_string(), get_code_from_char(upper)))
}

fn crop_and_fit_icon(img: &image::RgbaImage, target_size: u32) -> (Vec<u8>, u32, u32) {
    let (w, h) = img.dimensions();
    let mut min_x = w;
    let mut min_y = h;
    let mut max_x = 0u32;
    let mut max_y = 0u32;

    for (x, y, pixel) in img.enumerate_pixels() {
        if pixel[3] > 16 {
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
        }
    }

    let (crop_x, crop_y, crop_w, crop_h) = if min_x <= max_x && min_y <= max_y {
        (min_x, min_y, max_x - min_x + 1, max_y - min_y + 1)
    } else {
        (0, 0, w, h)
    };

    if crop_w == w && crop_h == h {
        let resized = image::imageops::resize(
            img,
            target_size,
            target_size,
            image::imageops::FilterType::Lanczos3,
        );
        return (resized.into_raw(), target_size, target_size);
    }

    let cropped = image::imageops::crop_imm(img, crop_x, crop_y, crop_w, crop_h).to_image();
    let pad = (target_size as f32 * 0.05).round() as u32;
    let inner = target_size.saturating_sub(pad * 2).max(1);

    let scale = (inner as f32 / crop_w as f32).min(inner as f32 / crop_h as f32);
    let scaled_w = ((crop_w as f32 * scale).round() as u32).clamp(1, inner);
    let scaled_h = ((crop_h as f32 * scale).round() as u32).clamp(1, inner);

    let resized = image::imageops::resize(
        &cropped,
        scaled_w,
        scaled_h,
        image::imageops::FilterType::Lanczos3,
    );

    let mut canvas = image::RgbaImage::new(target_size, target_size);
    let offset_x = ((target_size - scaled_w) / 2) as i64;
    let offset_y = ((target_size - scaled_h) / 2) as i64;
    image::imageops::overlay(&mut canvas, &resized, offset_x, offset_y);

    (canvas.into_raw(), target_size, target_size)
}

fn load_icon_rgba() -> (Vec<u8>, u32, u32) {
    let icon = include_bytes!("icon.png");
    let image = image::load_from_memory(icon)
        .expect("Failed to open icon path")
        .into_rgba8();
    crop_and_fit_icon(&image, 128)
}

fn load_icon() -> egui::IconData {
    let (rgba, width, height) = load_icon_rgba();
    egui::IconData {
        rgba,
        width,
        height,
    }
}

fn load_icon_texture(ctx: &egui::Context) -> egui::TextureHandle {
    let (rgba, width, height) = load_icon_rgba();
    let color_image =
        egui::ColorImage::from_rgba_unmultiplied([width as usize, height as usize], &rgba);
    ctx.load_texture("app_icon", color_image, egui::TextureOptions::LINEAR)
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([440.0, 440.0])
            .with_min_inner_size([380.0, 390.0])
            .with_resizable(true)
            .with_icon(load_icon()),
        ..Default::default()
    };
    eframe::run_native(
        "Keyboard Locker",
        options,
        Box::new(|cc| Box::new(KeyLockApp::new(cc))),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn sample_state() -> AppState {
        AppState {
            status: Status::Idle,
            unlock_key_code: 16,
            unlock_key_name: "Q".to_string(),
            devices: Vec::new(),
            selected_device: None,
            error_msg: None,
            locked_since: None,
            blocked_key_count: 0,
        }
    }

    #[test]
    fn test_key_code_roundtrip() {
        let mut seen_codes = HashSet::new();
        for ch in 'A'..='Z' {
            let code = get_code_from_char(ch);
            assert!(seen_codes.insert(code), "duplicate code for {ch}");
            assert_eq!(get_char_from_code(code), ch);
            assert_eq!(get_code_from_char(ch.to_ascii_lowercase()), code);
        }
        assert_eq!(get_code_from_char('!'), 16);
        assert_eq!(get_char_from_code(999), 'Q');
    }

    #[test]
    fn test_normalize_unlock_key() {
        assert_eq!(normalize_unlock_key("x"), Some(("X".to_string(), 45)));
        assert_eq!(normalize_unlock_key("q"), Some(("Q".to_string(), 16)));
        assert_eq!(normalize_unlock_key("1"), None);
        assert_eq!(normalize_unlock_key(""), None);
    }

    #[test]
    fn test_format_elapsed() {
        assert_eq!(ui::format_elapsed(0), "00:00");
        assert_eq!(ui::format_elapsed(59), "00:59");
        assert_eq!(ui::format_elapsed(65), "01:05");
        assert_eq!(ui::format_elapsed(3661), "01:01:01");
    }

    #[test]
    fn test_sync_selected_device() {
        let mut state = sample_state();
        let dev1 = InputDevice {
            name: "Alpha Keyboard".to_string(),
            path: PathBuf::from("/dev/input/event1"),
        };
        let dev2 = InputDevice {
            name: "Beta Keyboard".to_string(),
            path: PathBuf::from("/dev/input/event2"),
        };

        // Auto-selects first device
        assert!(sync_selected_device(
            &mut state,
            vec![dev1.clone(), dev2.clone()]
        ));
        assert_eq!(state.selected_device, Some(dev1.path.clone()));

        // Preserves existing selection when still connected
        state.selected_device = Some(dev2.path.clone());
        assert!(!sync_selected_device(
            &mut state,
            vec![dev1.clone(), dev2.clone()]
        ));
        assert_eq!(state.selected_device, Some(dev2.path.clone()));

        // Falls back to first available device when selected disconnects
        assert!(sync_selected_device(&mut state, vec![dev1.clone()]));
        assert_eq!(state.selected_device, Some(dev1.path.clone()));

        // Clears selection when list empties
        assert!(sync_selected_device(&mut state, Vec::new()));
        assert_eq!(state.selected_device, None);
    }

    #[test]
    fn test_crop_and_fit_icon() {
        let mut img = image::RgbaImage::new(100, 100);
        for y in 40..60 {
            for x in 30..70 {
                img.put_pixel(x, y, image::Rgba([220, 80, 40, 255]));
            }
        }

        let (rgba, w, h) = crop_and_fit_icon(&img, 64);
        assert_eq!((w, h), (64, 64));
        assert_eq!(rgba.len(), 64 * 64 * 4);

        let out = image::RgbaImage::from_raw(w, h, rgba).expect("valid rgba buffer");
        assert!(out.get_pixel(32, 32)[3] > 200);

        let mut min_x = w;
        let mut max_x = 0u32;
        for (x, _y, p) in out.enumerate_pixels() {
            if p[3] > 128 {
                min_x = min_x.min(x);
                max_x = max_x.max(x);
            }
        }
        assert!(max_x - min_x + 1 >= 50);
    }

    #[test]
    fn test_is_keyboard_device() {
        // Standard laptop keyboard
        assert!(is_keyboard_device(DeviceCapabilities {
            name: "AT Translated Set 2 keyboard",
            has_keyboard_keys: true,
            has_mouse_buttons: false,
            has_rel_xy: false,
        }));

        // Keyboard with media/scroll dial (no REL_X/REL_Y)
        assert!(is_keyboard_device(DeviceCapabilities {
            name: "DELL Technologies Keyboard",
            has_keyboard_keys: true,
            has_mouse_buttons: false,
            has_rel_xy: false,
        }));

        // Gaming mouse exposing macro keys
        assert!(!is_keyboard_device(DeviceCapabilities {
            name: "Logitech X2 SUPERSTRIKE",
            has_keyboard_keys: true,
            has_mouse_buttons: true,
            has_rel_xy: true,
        }));

        // Gaming mouse secondary macro node without pointer bits
        assert!(!is_keyboard_device(DeviceCapabilities {
            name: "Gaming Mouse",
            has_keyboard_keys: true,
            has_mouse_buttons: false,
            has_rel_xy: false,
        }));

        // Combo dongle keyboard node without pointer bits
        assert!(is_keyboard_device(DeviceCapabilities {
            name: "2.4G Keyboard Mouse",
            has_keyboard_keys: true,
            has_mouse_buttons: false,
            has_rel_xy: false,
        }));

        // Touchpad / non-keyboard device
        assert!(!is_keyboard_device(DeviceCapabilities {
            name: "Synaptics TM3394-001",
            has_keyboard_keys: false,
            has_mouse_buttons: true,
            has_rel_xy: false,
        }));
    }
}
