<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/banner-dark-bg.png">
    <img src="assets/banner-light-bg.png" alt="AccessNow" height="72">
  </picture>
</p>

# AccessNow – self-hosted remote desktop (Rust)

See and control a Windows, macOS or Linux computer from **any browser**: another laptop, a phone or a tablet.
Install the app on the computer you want to control. On the other device you only open a web page,
so there is nothing to install there. You can also add the page to the home screen as an app.

```
 ┌──────────────── computer to control ───────────────┐          ┌──── your phone / laptop ────┐
 │  accessnow.exe  (one Rust binary)                  │          │  any browser                │
 │   • screen capture → changed regions → JPEG        │◀── WS ──▶│  http(s)://…/?id=123456789  │
 │   • mouse / keyboard / clipboard injection         │          │  canvas + touch/mouse/keys  │
 │   • built-in relay + web viewer (port 8080)        │          └─────────────────────────────┘
 │   • optional public https tunnel                   │
 └────────────────────────────────────────────────────┘
          ▲  (or: agent dials OUT to your own relay on a VPS: works behind any NAT/firewall)
```

**Free to use, no account needed, open source (Apache-2.0).** Internet access goes through Cloudflare's free quick tunnel,
which needs no sign-up and costs nothing.

## Download

**Website:** https://charankosari.github.io/AccessNow/. It picks the right file for your system.

| System | Download |
|---|---|
| Windows | [**AccessNow-Setup.exe**](https://github.com/charankosari/AccessNow/releases/latest/download/AccessNow-Setup.exe) (installer) · [portable .exe](https://github.com/charankosari/AccessNow/releases/latest/download/accessnow-windows-x64.exe) |
| macOS (Apple Silicon + Intel) | [**AccessNow.dmg**](https://github.com/charankosari/AccessNow/releases/latest/download/AccessNow.dmg) |
| Linux (Ubuntu / Debian / Mint) | [**accessnow-linux-x64.deb**](https://github.com/charankosari/AccessNow/releases/latest/download/accessnow-linux-x64.deb) · [other distributions](https://github.com/charankosari/AccessNow/releases/latest/download/accessnow-linux-x64) |

Download it, open it, and that's all. All versions are on the [Releases page](https://github.com/charankosari/AccessNow/releases).

## One-command install

Run this on the computer you want to control. It detects the system and installs the right download:

| System | Command |
|---|---|
| Linux / macOS | `curl -fsSL https://raw.githubusercontent.com/charankosari/AccessNow/main/accessnow.sh \| sh` |
| Windows (PowerShell) | `irm https://raw.githubusercontent.com/charankosari/AccessNow/main/accessnow.ps1 \| iex` |

To pick the system yourself, use `sh accessnow.sh --linux`, `--mac`, `--windows` or `--auto` (the default).
With curl, add the option like this: `curl -fsSL …/accessnow.sh | sh -s -- --linux`.
- `--linux` installs the `.deb` on Ubuntu, Debian and Mint (asks for your password). On other distributions it installs for your user only.
- `--mac` copies AccessNow.app to Applications. `--windows` runs the setup silently, from Git Bash or WSL.
- If you pick a system other than the one you're on, the script only downloads that installer to the current folder, so you can copy it over.
- `--version v1.2.3` installs a specific release. `--no-open` installs without opening the app.
- `--source` builds AccessNow on the computer instead of downloading it. The script also does this by itself
  when there is no release to download. It installs what the build needs: Rust (in `~/.cargo`), Apple's command
  line tools on a Mac (click **Install** when macOS asks), or the compiler and libraries on Linux through
  apt/dnf/pacman/zypper (asks for your password). The first build takes a few minutes.

AccessNow opens afterwards. On Linux and macOS, the **Set up this computer** screen asks about internet sharing, start at login
and keep awake. The Windows install uses the setup's defaults (all three on).

## Quick start (for everyone)

1. On the computer you want to control, download **`AccessNow-Setup.exe`** from the **Releases** page and open it.
   - Windows may show *"Windows protected your PC"* because the file isn't code-signed. Click **More info → Run anyway**.
2. Follow the setup wizard: **Welcome → License → choose options → Install → Finish**.
   - Options: share on the internet (free Cloudflare tunnel, downloaded during setup with a progress bar),
     start at login, keep the computer awake, desktop shortcut.
   - No admin rights are needed. Uninstall it from **Settings → Apps → AccessNow**.
   - When AccessNow opens, Windows Firewall may ask about network access. Click **Allow**.
   - Prefer no installer? Download `accessnow-windows-x64.exe` instead and double-click it. A **Set up this computer**
     screen then sets up the same things with one click. On Linux, use `accessnow-linux-x64` the same way.
3. On your phone or another laptop, scan the QR code in the window (choose *Anywhere* or *Same Wi-Fi* above it),
   then enter the **ID** and **password** shown in the window. You're in.
   - If port 8080 is blocked (for example by a VPN), the app picks the next free port and shows it.

Everything can be changed later in the **Settings** tab: **Share on the internet**, **Start with Windows**,
**Allow remote control**, **Keep this computer awake**. From the command line, `accessnow.exe --install` does the same as
*Start with Windows*.

### From anywhere on the internet (no server needed)

Turn on **Share on the internet** in the **Settings** tab (or start once with `accessnow.exe --tunnel`).
The switch works instantly and is remembered. When it is OFF, no tunnel process runs and only the same Wi-Fi works.
This uses Cloudflare's free *quick tunnel*: no account, no sign-up, no card, no charges and no time limit.
This creates a free `https://<random>.trycloudflare.com` address (shown in the window under *Anywhere*).
It downloads Cloudflare's `cloudflared` the first time. Open that address from anywhere.
The address changes every time the app restarts. For a permanent address, use your own relay (below).

### Fixed address on your own (sub)domain – free Cloudflare Tunnel

Cloudflare Tunnels cost nothing (free Cloudflare account). The only requirement is that the domain's DNS
is managed by Cloudflare (free plan).
1. In the Cloudflare dashboard: **Zero Trust → Networks → Tunnels → Create a tunnel** (type *Cloudflared*), name it.
2. Copy the token from the install command it shows (the long text after `--token`).
3. **Public hostname**: subdomain e.g. `remote`, your domain, service `HTTP` → `localhost:8090`
   (the port shown in the AccessNow window).
4. On the computer, once:
   `accessnow.exe --port 8090 --tunnel-token <TOKEN> --public-url https://remote.yourdomain.com`
   These settings are saved, so autostart (`--install`) brings the same address back after every reboot.

### Staying reachable / stopping
- While AccessNow is open the computer does not go to sleep, and the screen stays on so it doesn't lock itself.
  Anyone near the computer can use it, so turn off *Keep the screen on and unlocked* (or use `--allow-screen-off`)
  in shared places: the screen then stays on only while someone is connected. Locking it yourself (Win+L) still works,
  and so do lock rules set by a company. Turn off both with *Keep this computer awake* or `--allow-sleep`. Optional: *Keep working when the lid is closed (while plugged in)*.
- **Closing the window stops everything**: viewers are disconnected and the internet address goes offline.

### Your own relay (permanent address, many computers)

Run the relay on any always-on machine or VPS (it needs no GUI libraries):
```
docker build -t accessnow-relay .
docker run -d -p 8080:8080 -e ACCESSNOW_RELAY_KEY=pick-a-secret accessnow-relay
```
Put HTTPS in front of it (Caddy / nginx / Cloudflare), then on each computer:
```
accessnow.exe --relay https://remote.example.com --relay-key pick-a-secret
```
Agents dial out to the relay, so the controlled computers need **no port forwarding**.
Open `https://remote.example.com` on any device and enter the ID of the computer you want.

## macOS

Works on macOS 11 (Big Sur) and newer, on Apple Silicon and Intel (one universal app).

1. Download **`AccessNow.dmg`** from the **Releases** page, open it and drag **AccessNow** to **Applications**.
2. Open AccessNow from Applications. The app is not notarized yet, so the first time macOS blocks it:
   - macOS 15 (Sequoia) and newer: **System Settings → Privacy & Security**, scroll down, **Open Anyway**.
   - macOS 14 and older: right-click (or Control-click) AccessNow → **Open** → **Open**.
   - Or in Terminal: `xattr -dr com.apple.quarantine /Applications/AccessNow.app`
3. macOS then asks for two permissions. The window shows a yellow card until both are on:
   - **Screen Recording**: so the other device can see the screen. Switch AccessNow on, then press
     **Restart AccessNow** in the window (macOS only applies this permission after a restart).
   - **Accessibility**: so the other device can use the mouse and keyboard. This one works without a restart.
4. Connect from your phone or laptop exactly as on Windows (QR code, ID, password).

Notes:
- *Start when I log in* adds a LaunchAgent (`~/Library/LaunchAgents/com.accessnow.agent.plist`).
  macOS shows a "Background item added" notice. That is expected.
- *Keep this computer awake* uses the built-in `caffeinate`. A MacBook still sleeps when the lid is closed
  unless an external display, keyboard and power are connected (clamshell mode).
- Keys are sent by position: Ctrl = Control, Alt = Option, Windows/Meta = Command. From a Windows or Android
  viewer, use the Command key (Windows key) for copy/paste shortcuts on the Mac.
- `cloudflared` is downloaded automatically, or used from Homebrew if installed (`brew install cloudflared`).
- Settings live in `~/Library/Application Support/accessnow/config.json`.
- Build it yourself on a Mac (needs Xcode Command Line Tools and Rust):
  `./packaging/macos/build-app.sh` → `dist/AccessNow.app`, `dist/AccessNow.dmg`.
- Every rebuilt copy with an ad-hoc signature is a "new app" to macOS, so the permissions must be switched on again.
  A Developer ID signature (`MACOS_SIGN_IDENTITY=… ./packaging/macos/build-app.sh`) avoids that.

## Linux

Works on Ubuntu 22.04+, Debian 12+, Fedora 38+, Linux Mint, Pop!_OS and similar, on **both X11 and Wayland**.

1. Download **`accessnow-linux-x64.deb`** from the **Releases** page and double-click it (or run
   `sudo apt install ./accessnow-linux-x64.deb`). AccessNow then appears in the app menu.
   - Other distributions: download `accessnow-linux-x64`, then `chmod +x accessnow-linux-x64 && ./accessnow-linux-x64`.
     The **Set up this computer** screen (or `--install`) adds it to the app menu and starts it at login.
2. Open AccessNow. On **Wayland** (the default on Ubuntu, Fedora and Debian) your desktop asks once whether
   AccessNow may share the screen and control the mouse and keyboard. Pick the screen(s), allow remote
   interaction and press **Share**. Tick **Remember** if it is offered (GNOME 46+, KDE Plasma 6), so you are
   not asked again after a restart. If you said no or stopped sharing from the top bar, press
   **Allow screen sharing** in the window.
   On **X11 / Xorg** nothing has to be allowed.

Good to know:
- Wayland uses the desktop's own screen-sharing service (xdg-desktop-portal + PipeWire), which GNOME and KDE Plasma
  include. Desktops without remote-control support in their portal (for example Sway and other wlroots desktops)
  can be watched but not controlled. Choose an Xorg session on the login screen for full control there.
- Without a display (`DISPLAY` / `WAYLAND_DISPLAY` unset), it runs headless and prints the ID and password.
- Build it yourself (Debian/Ubuntu):
  `sudo apt install build-essential pkg-config libclang-dev libpipewire-0.3-dev libspa-0.2-dev libxcb1-dev libxcb-randr0-dev libxcb-shm0-dev libdbus-1-dev libgbm-dev libegl-dev libgl-dev libwayland-dev libxkbcommon-dev libxkbcommon-x11-0`
  then `cargo build --release` (on Ubuntu 22.04, Mint 21 and Pop!_OS 22.04 first run
  `export PKG_CONFIG_PATH="$(sh packaging/linux/pipewire-headers.sh target/pipewire-headers)"`), and `bash packaging/linux/build-deb.sh` for the `.deb`.
  The included GitHub Actions workflow builds the Windows, macOS and Linux downloads.

## Using the viewer

| Desktop browser | Phone / tablet |
|---|---|
| Mouse, wheel and keyboard work as on the remote machine. | **Trackpad mode** (default): drag = move pointer, tap = click, tap-then-drag = drag, long-press or two-finger tap = right-click, two-finger drag = scroll, pinch = zoom (view follows the pointer). |
| ⛶ Full screen also captures Alt+Tab / Win keys (Chrome/Edge). | **Direct touch** mode: tap exactly where you want to click. |
| **Keys** menu: Alt+Tab, Win+D, Task Manager, Ctrl+C/V, F1–F12… | ⌨ opens the phone keyboard plus a bar with Ctrl/Alt/Shift/Win (sticky), Esc, Tab, arrows… Three-finger tap also toggles it. |
| 📋 Clipboard: Ctrl+C / Ctrl+V work between both devices (sync can be switched off here, and *Share clipboard* in the window turns it off for everyone). You can also send, type or fetch text by hand. | Quality: *Fast* for mobile data, *Sharp* for reading small text. |

### Hearing the computer's sound

Turn on **Share sound** in the AccessNow window (under *Settings*, off by default, also `--share-sound`). Connected
devices then hear what that computer plays: videos, music, calls, notifications. The microphone is never recorded.
- 🔊 in the viewer's toolbar mutes it on that device only. If you hear nothing at first, click or tap once:
  browsers only start sound after that.
- It uses about 50 KB/s, and nothing while the computer is silent.
- On Windows the computer itself can be turned down or muted: you still hear it at full level, the room does not.
  (With a few sound cards, muting leaves out the voices of films in surround sound. Set the volume to 0 instead.)
- Windows needs nothing else. macOS needs version 13 or newer and the Screen Recording permission AccessNow already uses.
  Linux needs `parec` (package `pulseaudio-utils`, or `libpulse` on Arch), which the `.deb` installs.
- No sound is played when you open the viewer on the shared computer itself, because it would echo.

### Talking with the person at the computer (Windows)

Press 🎤 in the viewer's toolbar and speak: your voice comes out of that computer's speakers. To answer, the person
there presses **Talk** in the AccessNow window, and everyone connected hears them.
- Both microphones are off until someone turns them on, and go off when the connection ends. The computer's microphone
  can't be turned on by a click or key sent through AccessNow. (Somebody who controls a computer can still start other
  programs on it, so only give the password to people you trust.)
- The viewer needs the `https://` address: browsers block the microphone on `http://` same-Wi-Fi addresses.
- With several viewers connected, they hear the computer's side but not each other.
- While a viewer's microphone is on, *Share sound* leaves out the centre channel of films in surround sound.
- *Settings → Voice call* turns it off: then nobody can talk through the speakers.

*Remember on this device* stores a derived key, not your password, so next time one tap connects.

## Options

```
accessnow [--relay URL|local] [--port 8080] [--tunnel | --no-tunnel] [--relay-key KEY]
          [--tunnel-token TOKEN --public-url https://remote.example.com] [--allow-sleep | --keep-awake]
          [--allow-screen-off | --screen-on]
          [--password PW | --new-password] [--name NAME] [--view-only | --allow-control]
          [--share-sound | --no-sound]
          [--headless] [--minimized] [--show] [--install | --uninstall] [--config FILE]
accessnow relay [--host 0.0.0.0] [--port 8080] [--agent-key KEY]
```
Settings are saved in `%APPDATA%\AccessNow\config.json` (Windows), `~/Library/Application Support/accessnow/config.json` (macOS)
or `~/.config/accessnow/config.json` (Linux).

## Security

- **The password never crosses the network.** The computer sends a random challenge and the viewer answers
  with HMAC-SHA256 over a key derived from the password. The relay cannot learn the password.
- After 5 wrong passwords, logins are locked with exponential back-off.
- The window always shows who is connected. You can **Disconnect** everyone, or turn off **Allow remote control** so they can only watch.
- With `--relay-key`, strangers cannot register their machines on your relay.
- Video is not end-to-end encrypted beyond the transport. **Use HTTPS** (the `--tunnel` option or your relay behind TLS)
  whenever you go over the internet. Plain `http://` is fine only on your own Wi-Fi.
- Anyone with the ID and password can control the computer. Use a strong permanent password if you enable autostart.

## Known limits

- Windows: the login screen / UAC prompts (secure desktop) can't be captured or controlled by a normal user
  process. Administrator windows (Task Manager, installers) can be seen but not
  controlled, unless AccessNow itself runs as administrator; clicking outside such a window, Alt+Tab and Win+D work. Ctrl+Alt+Del cannot be injected.
- macOS: the login window and FileVault unlock screen can't be shared (AccessNow runs inside your user session).
  Screen capture uses CoreGraphics. A ScreenCaptureKit backend would be faster on 4K/5K Retina screens.
- Linux: the login screen can't be shared (AccessNow runs inside your user session). If the screen locks while
  you are connected, type your password through the viewer.
- No file transfer yet. Text copy and paste works (Ctrl+C / Ctrl+V).
- Sound sharing is one way (that computer → you) and never includes a microphone. Voice calls work when the shared
  computer runs Windows; not on macOS and Linux yet.
- Screen capture uses GDI on Windows (about 15–30 fps for 1080p, less on very large monitors).
  DXGI capture is the next performance step.

## Contributing

Pull requests are welcome. See [CONTRIBUTING.md](CONTRIBUTING.md): `cargo run --release` is all you need.
Releases are built by GitHub Actions when a `v*` tag is pushed.

## How it works (code map)

| File | What it does |
|---|---|
| `src/main.rs` | CLI, starts relay/agent, window or headless mode |
| `src/relay.rs` | axum server: web viewer, agent registry, viewer⇄agent byte pipe |
| `src/agent.rs` | relay connection, auth, per-viewer session, frame pacing (ack-based flow control), tunnel |
| `src/wayland.rs` | Linux Wayland: Remote Desktop portal session, PipeWire video stream, input through the portal |
| `src/capture.rs` | xcap capture → SIMD resize → dirty-region detection → JPEG (sharp 4:4:4 refresh when idle) |
| `src/audio.rs` | sound sharing: records the computer's output (WASAPI / ScreenCaptureKit / PulseAudio), ADPCM packets |
| `src/voice.rs` | voice call: viewer's microphone → speakers, this microphone → viewers (echo removal by Windows) |
| `src/input.rs` | enigo / Win32 input thread, layout-independent key mapping, clipboard |
| `src/gui.rs` | egui window: ID, password, status, sessions |
| `src/power.rs` | keep awake while open, lid-close option (Windows) |
| `src/install.rs` | per-user install + autostart (Windows Run key / LaunchAgent / XDG autostart) |
| `web/` | viewer (HTML/CSS/JS, embedded into the binary) |
| `assets/` | logo and icons; `python assets/make_assets.py assets/logo-source.png .` regenerates them all |
| `installer/` | Windows setup wizard (Inno Setup) |
| `packaging/` | macOS app + .dmg, Linux .deb |
| `build.rs` | puts the icon into `accessnow.exe` |
