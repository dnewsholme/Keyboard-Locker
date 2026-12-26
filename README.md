# Keyboard Locker

![CI](https://github.com/dnewsholme/Keyboard-Locker/actions/workflows/ci.yml/badge.svg)

![Keyboard Locker header](./resources/header.png)

A modern, lightweight Linux utility to lock your keyboard input at the kernel (`evdev`) level while keeping your mouse, screen, and running applications active.

## Use Cases

* **Cat Proofing:** Stop your cat from walking across your keyboard and sending unfinished emails, closing windows, or pausing your music.
* **Disable Laptop Keyboard:** When using an external keyboard, lock the internal one to prevent accidental keypresses.
* **Child Safety:** Let toddlers watch videos or view photos without accidentally stopping playback or pressing shortcuts.
* **Cleaning:** Wipe down your keyboard without shutting down or unplugging the device.

## Features

* **System-Level Lock:** Uses `evdev` to grab the keyboard directly — works cleanly on both **Wayland** and **X11**.
* **Smart Keyboard Detection:** Filters out mice, touchpads, and pointer devices, displays connection badges (`USB`, `BT`, `Internal`, `HID`, `Virtual`), and hides duplicate virtual nodes by default (with a one-click toggle to reveal them).
* **Flexible Unlock Combos:** Choose `Ctrl`, `Ctrl + Shift`, or `Ctrl + Alt` combined with `A`–`Z`, `Esc`, or `F1`–`F12` (default: `Ctrl + Q`).
* **Auto-Unlock Timer:** Optionally release the keyboard automatically after `5m`, `15m`, `30m`, or `1h`, with a live countdown and progress bar while locked.
* **Focused Locked View:** Displays the locked keyboard, connection badge, elapsed duration, and a live count of blocked keypresses.
* **System Tray & Notifications:** StatusNotifierItem tray icon with live lock indicator and quick **Lock / Unlock / Show Window / Quit** menu, plus toggleable desktop notifications.
* **Saved Preferences:** Remembers your selected keyboard, unlock shortcut, auto-unlock timer, notification setting, and virtual-device filter in `~/.config/keyboard-locker/config.conf`.

## Installation

### Arch Linux

A `PKGBUILD` is provided for installation on Arch Linux:

```bash
makepkg -si
```

Reload the udev rules after install:

```bash
sudo udevadm control --reload-rules && sudo udevadm trigger --subsystem-match=input --action=change
```

Add your user to the `input` group (and reboot):

```bash
sudo usermod -aG input $USER
```

### Other Linux Distributions (Debian, Ubuntu, Fedora, etc.)

#### 1. Install Dependencies

You need the Rust toolchain (`cargo`) and development libraries for Wayland and OpenGL.

**Debian / Ubuntu / Mint:**

```bash
sudo apt update
sudo apt install build-essential libxkbcommon-dev libwayland-dev libglvnd-dev pkg-config
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

**Fedora / RHEL:**

```bash
sudo dnf install gcc libxkbcommon-devel wayland-devel libglvnd-devel
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

#### 2. Build and Install

```bash
chmod +x install.sh
./install.sh
```

This compiles the release binary, installs it to `/usr/local/bin`, installs the icon and `.desktop` entry, and adds the udev rule.

## Usage

1. Launch **Keyboard Locker** from your application menu.
2. Pick the keyboard to lock (connection badges like `USB` and `Internal` help distinguish devices).
3. Optionally configure your **Unlock Shortcut**, **Auto-unlock timer**, and **Desktop notifications** — all settings are saved automatically.
4. Click **Lock Keyboard** (or toggle from the system tray icon).
5. To unlock, press your configured shortcut (default `Ctrl + Q`), click **Unlock Keyboard**, or use the system tray menu.

## Uninstallation

If installed via `install.sh`:

```bash
sudo rm /usr/local/bin/keyboard-locker
sudo rm /usr/share/pixmaps/keyboard-locker.png
sudo rm /usr/share/applications/keyboard-locker.desktop
sudo rm /etc/udev/rules.d/99-keyboard-locker.rules
```

## Troubleshooting

### No Keyboards Detected

If the dropdown is empty, your user likely lacks permission to read `/dev/input/` devices:

1. Add your user to the `input` group:
   ```bash
   sudo usermod -aG input $USER
   ```
2. **Reboot** your computer (logging out and back in is often not enough).

### Lock Failed / Device Busy

* Another application may hold an exclusive grab on the device.
* The keyboard may have disconnected or changed `/dev/input/eventX` path (e.g., KVM switch). Click **Refresh** and try again.

### Cannot Unlock

1. Make sure you hold the exact configured modifiers (`Ctrl`, `Ctrl + Shift`, or `Ctrl + Alt`) and key (default `Q`).
2. Click **Unlock Keyboard** with your mouse (mouse clicks stay active) or use the system tray menu.
3. **Emergency Unlock:** Unplugging the keyboard immediately releases the grab.
