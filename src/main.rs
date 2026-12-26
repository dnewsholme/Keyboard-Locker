mod config;
mod devices;
mod keys;
mod notify_tray;
mod ui;

use std::collections::HashSet;
use std::os::unix::io::AsRawFd;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, unbounded};
use eframe::egui;
use evdev::{Device, Key};

use config::AppConfig;
use devices::{InputDevice, build_lock_candidates, filter_visible_devices, scan_devices};
use keys::{UnlockKey, UnlockModifier, format_shortcut};
use notify_tray::{TrayCommand, TraySnapshot, send_notification, spawn_tray, update_tray};

#[derive(PartialEq, Clone)]
pub struct AppState {
    pub status: Status,
    pub unlock_modifier: UnlockModifier,
    pub unlock_key: UnlockKey,
    pub all_devices: Vec<InputDevice>,
    pub devices: Vec<InputDevice>,
    pub selected_device: Option<PathBuf>,
    pub preferred_device_name: Option<String>,
    pub preferred_device_path: Option<PathBuf>,
    pub busy_device_paths: HashSet<PathBuf>,
    pub hide_virtual_duplicates: bool,
    pub auto_unlock_secs: Option<u64>,
    pub unlock_deadline: Option<Instant>,
    pub notifications_enabled: bool,
    pub error_msg: Option<String>,
    pub locked_since: Option<Instant>,
    pub blocked_key_count: u64,
}

impl AppState {
    pub fn shortcut_label(&self) -> String {
        format_shortcut(self.unlock_modifier, self.unlock_key)
    }

    pub fn selected_device_info(&self) -> Option<&InputDevice> {
        let sel = self.selected_device.as_ref()?;
        self.devices
            .iter()
            .find(|d| &d.path == sel)
            .or_else(|| self.all_devices.iter().find(|d| &d.path == sel))
    }

    pub fn to_config(&self) -> AppConfig {
        let selected_info = self.selected_device_info();
        AppConfig {
            selected_device_name: selected_info
                .map(|d| d.name.clone())
                .or_else(|| self.preferred_device_name.clone()),
            selected_device_path: self
                .selected_device
                .clone()
                .or_else(|| self.preferred_device_path.clone()),
            unlock_modifier: self.unlock_modifier,
            unlock_key: self.unlock_key,
            auto_unlock_secs: self.auto_unlock_secs,
            notifications_enabled: self.notifications_enabled,
            hide_virtual_duplicates: self.hide_virtual_duplicates,
        }
    }

    pub fn tray_snapshot(&self) -> TraySnapshot {
        TraySnapshot {
            locked: self.status == Status::Locked,
            device_name: self.selected_device_info().map(|d| d.name.clone()),
            shortcut_label: self.shortcut_label(),
            can_lock: self.selected_device.is_some(),
        }
    }
}

#[derive(PartialEq, Eq, Clone)]
pub enum Status {
    Idle,
    Locked,
}

#[derive(Debug, Clone)]
enum WorkerEvent {
    Locked,
    GrabbedFallback {
        busy_paths: Vec<PathBuf>,
        active_path: PathBuf,
    },
    UnlockedByHotkey,
    UnlockedByTimer,
    UnlockedByUser,
    LockError(String),
}

struct KeyLockApp {
    state: Arc<Mutex<AppState>>,
    unlock_tx: Option<Sender<()>>,
    worker_event_rx: Receiver<WorkerEvent>,
    worker_event_tx: Sender<WorkerEvent>,
    tray_handle: Option<ksni::blocking::Handle<notify_tray::LockerTray>>,
    tray_cmd_rx: Receiver<TrayCommand>,
    last_tray_snapshot: TraySnapshot,
    app_icon: egui::TextureHandle,
    copied_at: Option<Instant>,
}

impl KeyLockApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        ui::configure_style(&cc.egui_ctx);

        let app_icon = load_icon_texture(&cc.egui_ctx);
        let cfg = AppConfig::load();
        let initial_devices = scan_devices();

        let mut initial_state = AppState {
            status: Status::Idle,
            unlock_modifier: cfg.unlock_modifier,
            unlock_key: cfg.unlock_key,
            all_devices: Vec::new(),
            devices: Vec::new(),
            selected_device: None,
            preferred_device_name: cfg.selected_device_name,
            preferred_device_path: cfg.selected_device_path,
            busy_device_paths: HashSet::new(),
            hide_virtual_duplicates: cfg.hide_virtual_duplicates,
            auto_unlock_secs: cfg.auto_unlock_secs,
            unlock_deadline: None,
            notifications_enabled: cfg.notifications_enabled,
            error_msg: None,
            locked_since: None,
            blocked_key_count: 0,
        };
        sync_selected_device(&mut initial_state, initial_devices);

        let last_tray_snapshot = initial_state.tray_snapshot();
        let state = Arc::new(Mutex::new(initial_state));

        let (worker_event_tx, worker_event_rx) = unbounded();
        let (tray_cmd_tx, tray_cmd_rx) = unbounded();
        let tray_handle = spawn_tray(last_tray_snapshot.clone(), tray_cmd_tx, cc.egui_ctx.clone());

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
            worker_event_rx,
            worker_event_tx,
            tray_handle,
            tray_cmd_rx,
            last_tray_snapshot,
            app_icon,
            copied_at: None,
        }
    }

    fn start_lock(&mut self, path: PathBuf, ctx: &egui::Context) {
        let (modifier, key, auto_unlock_secs, candidate_paths) = {
            let mut state = self.state.lock().unwrap();
            if state.status == Status::Locked {
                return;
            }
            let now = Instant::now();
            state.status = Status::Locked;
            state.error_msg = None;
            state.locked_since = Some(now);
            state.unlock_deadline = state
                .auto_unlock_secs
                .map(|secs| now + Duration::from_secs(secs));
            state.blocked_key_count = 0;

            let candidates =
                build_lock_candidates(&path, &state.all_devices, &state.busy_device_paths);
            (
                state.unlock_modifier,
                state.unlock_key,
                state.auto_unlock_secs,
                candidates,
            )
        };

        let (tx, rx) = unbounded::<()>();
        self.unlock_tx = Some(tx);

        let thread_state = Arc::clone(&self.state);
        let thread_ctx = ctx.clone();
        let event_tx = self.worker_event_tx.clone();
        let deadline = auto_unlock_secs.map(|s| Instant::now() + Duration::from_secs(s));

        thread::spawn(move || {
            lock_worker(
                candidate_paths,
                rx,
                thread_state,
                thread_ctx,
                event_tx,
                modifier,
                key,
                deadline,
            );
        });

        self.sync_tray();
    }

    fn request_unlock(&self) {
        if let Some(tx) = &self.unlock_tx {
            let _ = tx.send(());
        }
    }

    fn sync_tray(&mut self) {
        let snapshot = self.state.lock().unwrap().tray_snapshot();
        if snapshot != self.last_tray_snapshot {
            self.last_tray_snapshot = snapshot.clone();
            update_tray(&self.tray_handle, snapshot);
        }
    }

    fn save_config(&self) {
        let cfg = self.state.lock().unwrap().to_config();
        cfg.save();
    }
}

pub fn sync_selected_device(state: &mut AppState, all_devices: Vec<InputDevice>) -> bool {
    let visible = filter_visible_devices(
        &all_devices,
        state.hide_virtual_duplicates,
        state.preferred_device_path.as_deref(),
        &state.busy_device_paths,
    );
    let list_changed = state.all_devices != all_devices || state.devices != visible;
    state.all_devices = all_devices;
    state.devices = visible;

    let prev_selected = state.selected_device.clone();

    // While locked, keep the currently grabbed device selected even if list filters change.
    if state.status == Status::Locked && state.selected_device.is_some() {
        return list_changed;
    }

    let still_present = state
        .selected_device
        .as_ref()
        .is_some_and(|sel| state.devices.iter().any(|d| &d.path == sel));

    if !still_present {
        // Try saved path, then saved name, then first visible device.
        let by_path = state.preferred_device_path.as_ref().and_then(|pref_path| {
            state
                .devices
                .iter()
                .find(|d| &d.path == pref_path)
                .map(|d| d.path.clone())
        });
        let by_name = by_path.or_else(|| {
            state.preferred_device_name.as_ref().and_then(|pref_name| {
                state
                    .devices
                    .iter()
                    .find(|d| d.name.eq_ignore_ascii_case(pref_name))
                    .map(|d| d.path.clone())
            })
        });
        state.selected_device = by_name.or_else(|| state.devices.first().map(|d| d.path.clone()));
    }

    list_changed || prev_selected != state.selected_device
}

#[allow(clippy::too_many_arguments)]
fn lock_worker(
    candidate_paths: Vec<PathBuf>,
    rx: Receiver<()>,
    state: Arc<Mutex<AppState>>,
    ctx: egui::Context,
    event_tx: Sender<WorkerEvent>,
    modifier: UnlockModifier,
    target_key: UnlockKey,
    deadline: Option<Instant>,
) {
    let mut grabbed: Option<(Device, PathBuf)> = None;
    let mut tried_busy = Vec::new();
    let mut last_error: Option<String> = None;

    for candidate in &candidate_paths {
        let mut device = match Device::open(candidate) {
            Ok(d) => d,
            Err(e) => {
                last_error = Some(format!("Failed to open device: {e}"));
                continue;
            }
        };

        println!(
            "Attempting to grab device: {} ({})",
            device.name().unwrap_or("Unknown"),
            candidate.display()
        );
        match device.grab() {
            Ok(()) => {
                println!("Device grabbed successfully: {}", candidate.display());
                grabbed = Some((device, candidate.clone()));
                break;
            }
            Err(e) if e.raw_os_error() == Some(libc::EBUSY) => {
                eprintln!("Device busy ({}), checking fallback", candidate.display());
                tried_busy.push(candidate.clone());
                last_error = Some(format!("Lock failed: {e}"));
            }
            Err(e) => {
                eprintln!("Failed to grab device: {e}");
                last_error = Some(format!("Lock failed: {e}"));
            }
        }
    }

    let Some((mut device, active_path)) = grabbed else {
        let msg = if !tried_busy.is_empty() && tried_busy.len() == candidate_paths.len() {
            "Device is busy — already grabbed by another app (such as an overlay or input remapper)."
                .to_string()
        } else {
            last_error.unwrap_or_else(|| "Lock failed: no available keyboard device".to_string())
        };
        let mut s = state.lock().unwrap();
        s.error_msg = Some(msg.clone());
        s.status = Status::Idle;
        s.locked_since = None;
        s.unlock_deadline = None;
        drop(s);
        let _ = event_tx.send(WorkerEvent::LockError(msg));
        ctx.request_repaint();
        return;
    };

    if !tried_busy.is_empty() {
        let mut s = state.lock().unwrap();
        s.busy_device_paths.extend(tried_busy.iter().cloned());
        s.selected_device = Some(active_path.clone());
        drop(s);
        let _ = event_tx.send(WorkerEvent::GrabbedFallback {
            busy_paths: tried_busy,
            active_path: active_path.clone(),
        });
    }

    let _ = event_tx.send(WorkerEvent::Locked);
    ctx.request_repaint();

    set_nonblocking(device.as_raw_fd());

    let mut left_ctrl = false;
    let mut right_ctrl = false;
    let mut left_shift = false;
    let mut right_shift = false;
    let mut left_alt = false;
    let mut right_alt = false;

    let exit_event = loop {
        if rx.try_recv().is_ok() {
            break WorkerEvent::UnlockedByUser;
        }

        if let Some(dl) = deadline
            && Instant::now() >= dl
        {
            break WorkerEvent::UnlockedByTimer;
        }

        let mut unlocked_by_hotkey = false;
        let mut blocked_in_batch: u64 = 0;

        let mut fatal_error: Option<String> = None;

        match device.fetch_events() {
            Ok(events) => {
                for event in events {
                    if let evdev::InputEventKind::Key(key) = event.kind() {
                        let is_down = event.value() != 0;

                        match key {
                            Key::KEY_LEFTCTRL => left_ctrl = is_down,
                            Key::KEY_RIGHTCTRL => right_ctrl = is_down,
                            Key::KEY_LEFTSHIFT => left_shift = is_down,
                            Key::KEY_RIGHTSHIFT => right_shift = is_down,
                            Key::KEY_LEFTALT => left_alt = is_down,
                            Key::KEY_RIGHTALT => right_alt = is_down,
                            _ => {}
                        }

                        let ctrl = left_ctrl || right_ctrl;
                        let shift = left_shift || right_shift;
                        let alt = left_alt || right_alt;

                        if key.code() == target_key.code
                            && is_down
                            && modifier.is_satisfied(ctrl, shift, alt)
                        {
                            unlocked_by_hotkey = true;
                            break;
                        }

                        // Count fresh key presses (value == 1), ignoring repeats (2) and releases (0).
                        if event.value() == 1 {
                            blocked_in_batch += 1;
                        }
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
            Err(e) => {
                fatal_error = Some(format!("Device disconnected: {e}"));
            }
        }

        if let Some(msg) = fatal_error {
            eprintln!("{msg}");
            let _ = device.ungrab();
            let mut s = state.lock().unwrap();
            s.error_msg = Some(msg.clone());
            s.status = Status::Idle;
            s.locked_since = None;
            s.unlock_deadline = None;
            drop(s);
            let _ = event_tx.send(WorkerEvent::LockError(msg));
            ctx.request_repaint();
            return;
        }

        if blocked_in_batch > 0 && !unlocked_by_hotkey {
            state.lock().unwrap().blocked_key_count += blocked_in_batch;
            ctx.request_repaint();
        }

        if unlocked_by_hotkey {
            break WorkerEvent::UnlockedByHotkey;
        }

        thread::sleep(Duration::from_millis(10));
    };

    let _ = device.ungrab();
    let mut s = state.lock().unwrap();
    s.status = Status::Idle;
    s.locked_since = None;
    s.unlock_deadline = None;
    drop(s);
    let _ = event_tx.send(exit_event);
    ctx.request_repaint();
}

fn set_nonblocking(fd: std::os::unix::io::RawFd) {
    unsafe {
        let flags = libc::fcntl(fd, libc::F_GETFL);
        libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK);
    }
}

impl eframe::App for KeyLockApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // 1. Drain worker events (unlock notifications / errors)
        let mut tray_dirty = false;
        while let Ok(evt) = self.worker_event_rx.try_recv() {
            match evt {
                WorkerEvent::GrabbedFallback {
                    busy_paths,
                    active_path,
                } => {
                    {
                        let mut s = self.state.lock().unwrap();
                        s.busy_device_paths.extend(busy_paths);
                        s.selected_device = Some(active_path.clone());
                        s.preferred_device_path = Some(active_path);
                        let all = s.all_devices.clone();
                        sync_selected_device(&mut s, all);
                    }
                    self.save_config();
                }
                WorkerEvent::Locked => {
                    let (notif_enabled, device_name, shortcut, auto_unlock_secs) = {
                        let s = self.state.lock().unwrap();
                        let name = s
                            .selected_device_info()
                            .map(|d| d.name.clone())
                            .unwrap_or_else(|| "Keyboard".to_string());
                        (
                            s.notifications_enabled,
                            name,
                            s.shortcut_label(),
                            s.auto_unlock_secs,
                        )
                    };
                    let body = if let Some(secs) = auto_unlock_secs {
                        format!(
                            "{device_name} locked · Press {shortcut} to unlock (auto-unlocks in {})",
                            ui::format_elapsed(secs)
                        )
                    } else {
                        format!("{device_name} locked · Press {shortcut} to unlock")
                    };
                    send_notification(notif_enabled, "Keyboard Locked", &body);
                }
                WorkerEvent::UnlockedByHotkey => {
                    let (notif_enabled, device_name) = {
                        let s = self.state.lock().unwrap();
                        let name = s
                            .selected_device_info()
                            .map(|d| d.name.clone())
                            .unwrap_or_else(|| "Keyboard".to_string());
                        (s.notifications_enabled, name)
                    };
                    send_notification(
                        notif_enabled,
                        "Keyboard Unlocked",
                        &format!("{device_name} unlocked via shortcut"),
                    );
                }
                WorkerEvent::UnlockedByTimer => {
                    let (notif_enabled, device_name) = {
                        let s = self.state.lock().unwrap();
                        let name = s
                            .selected_device_info()
                            .map(|d| d.name.clone())
                            .unwrap_or_else(|| "Keyboard".to_string());
                        (s.notifications_enabled, name)
                    };
                    send_notification(
                        notif_enabled,
                        "Keyboard Unlocked",
                        &format!("{device_name} auto-unlock timer finished"),
                    );
                }
                WorkerEvent::UnlockedByUser => {
                    let (notif_enabled, device_name) = {
                        let s = self.state.lock().unwrap();
                        let name = s
                            .selected_device_info()
                            .map(|d| d.name.clone())
                            .unwrap_or_else(|| "Keyboard".to_string());
                        (s.notifications_enabled, name)
                    };
                    send_notification(
                        notif_enabled,
                        "Keyboard Unlocked",
                        &format!("{device_name} unlocked"),
                    );
                }
                WorkerEvent::LockError(msg) => {
                    let notif_enabled = self.state.lock().unwrap().notifications_enabled;
                    send_notification(notif_enabled, "Keyboard Locker Error", &msg);
                }
            }
            tray_dirty = true;
        }

        // 2. Drain system tray commands
        while let Ok(cmd) = self.tray_cmd_rx.try_recv() {
            match cmd {
                TrayCommand::ToggleLock => {
                    let (is_idle, selected) = {
                        let s = self.state.lock().unwrap();
                        (s.status == Status::Idle, s.selected_device.clone())
                    };
                    if is_idle {
                        if let Some(path) = selected {
                            self.start_lock(path, ctx);
                        }
                    } else {
                        self.request_unlock();
                    }
                }
                TrayCommand::ShowWindow => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
                TrayCommand::Quit => {
                    if self.unlock_tx.is_some() {
                        self.request_unlock();
                        thread::sleep(Duration::from_millis(60));
                    }
                    if let Some(handle) = self.tray_handle.take() {
                        handle.shutdown();
                    }
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        }

        // 3. Render UI
        let action = {
            let mut state = self.state.lock().unwrap();

            if state.status == Status::Idle && self.unlock_tx.is_some() {
                self.unlock_tx = None;
                tray_dirty = true;
            }

            ui::render_ui(ctx, &mut state, &self.app_icon, self.copied_at)
        };

        // 4. Handle UI actions
        if let Some(action) = action {
            match action {
                ui::UiAction::RefreshDevices => {
                    let devices = scan_devices();
                    let mut state = self.state.lock().unwrap();
                    sync_selected_device(&mut state, devices);
                    tray_dirty = true;
                }
                ui::UiAction::ToggleVirtualDuplicates => {
                    {
                        let mut state = self.state.lock().unwrap();
                        state.hide_virtual_duplicates = !state.hide_virtual_duplicates;
                        let all = state.all_devices.clone();
                        sync_selected_device(&mut state, all);
                    }
                    self.save_config();
                    tray_dirty = true;
                }
                ui::UiAction::PreferenceChanged => {
                    {
                        let mut state = self.state.lock().unwrap();
                        let selected = state
                            .selected_device_info()
                            .map(|info| (info.name.clone(), info.path.clone()));
                        if let Some((name, path)) = selected {
                            state.preferred_device_name = Some(name);
                            state.preferred_device_path = Some(path);
                        }
                    }
                    self.save_config();
                    tray_dirty = true;
                }
                ui::UiAction::Lock(path) => {
                    self.start_lock(path, ctx);
                }
                ui::UiAction::Unlock => {
                    self.request_unlock();
                }
                ui::UiAction::CopiedCommand => {
                    self.copied_at = Some(Instant::now());
                }
            }
        }

        if tray_dirty {
            self.sync_tray();
        } else {
            // Also keep tray synchronized if background scanner changed device list.
            self.sync_tray();
        }

        let is_locked = self.state.lock().unwrap().status == Status::Locked;
        let show_copied_toast = self
            .copied_at
            .map(|t| t.elapsed() < ui::COPIED_TOAST_DURATION)
            .unwrap_or(false);

        if is_locked || show_copied_toast {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if self.unlock_tx.is_some() {
            self.request_unlock();
            thread::sleep(Duration::from_millis(60));
        }
        if let Some(handle) = self.tray_handle.take() {
            handle.shutdown();
        }
    }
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
            .with_inner_size([460.0, 560.0])
            .with_min_inner_size([420.0, 520.0])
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
    use devices::DeviceConnection;

    fn sample_state() -> AppState {
        AppState {
            status: Status::Idle,
            unlock_modifier: UnlockModifier::Ctrl,
            unlock_key: keys::DEFAULT_KEY,
            all_devices: Vec::new(),
            devices: Vec::new(),
            selected_device: None,
            preferred_device_name: None,
            preferred_device_path: None,
            busy_device_paths: HashSet::new(),
            hide_virtual_duplicates: true,
            auto_unlock_secs: None,
            unlock_deadline: None,
            notifications_enabled: true,
            error_msg: None,
            locked_since: None,
            blocked_key_count: 0,
        }
    }

    #[test]
    fn test_format_elapsed() {
        assert_eq!(ui::format_elapsed(0), "00:00");
        assert_eq!(ui::format_elapsed(59), "00:59");
        assert_eq!(ui::format_elapsed(65), "01:05");
        assert_eq!(ui::format_elapsed(3661), "01:01:01");
    }

    #[test]
    fn test_sync_selected_device_preferences_and_virtual_filter() {
        let mut state = sample_state();
        state.preferred_device_name = Some("Beta Keyboard".to_string());

        let dev1 = InputDevice {
            name: "Alpha Keyboard".to_string(),
            path: PathBuf::from("/dev/input/event1"),
            connection: DeviceConnection::Usb,
        };
        let dev2 = InputDevice {
            name: "Beta Keyboard".to_string(),
            path: PathBuf::from("/dev/input/event2"),
            connection: DeviceConnection::Internal,
        };
        let dev2_virtual = InputDevice {
            name: "Beta Keyboard".to_string(),
            path: PathBuf::from("/dev/input/event264"),
            connection: DeviceConnection::Virtual,
        };

        // Selects preferred device by name and hides virtual duplicate
        assert!(sync_selected_device(
            &mut state,
            vec![dev1.clone(), dev2.clone(), dev2_virtual.clone()]
        ));
        assert_eq!(state.selected_device, Some(dev2.path.clone()));
        assert_eq!(state.devices.len(), 2);

        // Preserves existing selection when list is unchanged
        assert!(!sync_selected_device(
            &mut state,
            vec![dev1.clone(), dev2.clone(), dev2_virtual]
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
}
