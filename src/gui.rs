//! Desktop window for the host: ID, password, how to connect, who is connected, settings.
use eframe::egui::{self, Color32, CornerRadius, FontId, RichText, Stroke, TextStyle};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use crate::agent::Shared;
use crate::config::{pretty_id, random_password, Config};

// ---------------------------------------------------------------- theme ---
const BG: Color32 = Color32::from_rgb(13, 15, 20);
const CARD: Color32 = Color32::from_rgb(22, 25, 33);
const INSET: Color32 = Color32::from_rgb(15, 17, 23);
const BORDER: Color32 = Color32::from_rgb(38, 43, 54);
const TEXT: Color32 = Color32::from_rgb(230, 233, 240);
const MUTED: Color32 = Color32::from_rgb(139, 147, 167);
const ACCENT: Color32 = Color32::from_rgb(59, 130, 246);
const ACCENT_SOFT: Color32 = Color32::from_rgb(147, 190, 253);
const GREEN: Color32 = Color32::from_rgb(34, 197, 94);
const AMBER: Color32 = Color32::from_rgb(245, 158, 11);
const RED: Color32 = Color32::from_rgb(239, 68, 68);
const BTN: Color32 = Color32::from_rgb(36, 41, 52);
const BTN_HOVER: Color32 = Color32::from_rgb(48, 55, 69);

fn apply_theme(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    ctx.style_mut_of(egui::Theme::Dark, |s| {
        s.visuals = egui::Visuals::dark();
        let v = &mut s.visuals;
        v.panel_fill = BG;
        v.window_fill = CARD;
        v.extreme_bg_color = INSET;
        v.hyperlink_color = ACCENT_SOFT;
        v.override_text_color = Some(TEXT);
        v.selection.bg_fill = ACCENT.gamma_multiply(0.5);
        for (w, fill) in [
            (&mut v.widgets.noninteractive, CARD),
            (&mut v.widgets.inactive, BTN),
            (&mut v.widgets.hovered, BTN_HOVER),
            (&mut v.widgets.active, BTN_HOVER),
            (&mut v.widgets.open, BTN_HOVER),
        ] {
            w.corner_radius = CornerRadius::same(8);
            w.weak_bg_fill = fill;
        }
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
        v.widgets.inactive.bg_stroke = Stroke::NONE;
        v.widgets.hovered.bg_stroke = Stroke::new(1.0, Color32::from_rgb(70, 80, 100));

        s.spacing.item_spacing = egui::vec2(8.0, 8.0);
        s.spacing.button_padding = egui::vec2(12.0, 6.0);
        s.spacing.interact_size.y = 28.0;
        s.text_styles.insert(TextStyle::Heading, FontId::proportional(22.0));
        s.text_styles.insert(TextStyle::Body, FontId::proportional(14.5));
        s.text_styles.insert(TextStyle::Button, FontId::proportional(14.0));
        s.text_styles.insert(TextStyle::Small, FontId::proportional(12.0));
        s.text_styles.insert(TextStyle::Monospace, FontId::monospace(14.0));
    });
}

/// A rounded card with a title.
fn card<R>(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(14.0)
        .inner_margin(16.0)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if !title.is_empty() {
                ui.label(RichText::new(title.to_uppercase()).size(11.5).color(MUTED).strong());
                ui.add_space(2.0);
            }
            add(ui)
        })
        .inner
}

/// iOS-style on/off switch.
fn switch(ui: &mut egui::Ui, on: &mut bool) -> egui::Response {
    let size = egui::vec2(44.0, 24.0);
    let (rect, mut resp) = ui.allocate_exact_size(size, egui::Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    if ui.is_rect_visible(rect) {
        let t = ui.ctx().animate_bool(resp.id, *on);
        let off_col = if resp.hovered() { Color32::from_rgb(75, 82, 99) } else { Color32::from_rgb(60, 66, 80) };
        let bg = lerp_color(off_col, GREEN, t);
        let r = rect.height() / 2.0;
        ui.painter().rect_filled(rect, r, bg);
        let x = egui::lerp((rect.left() + r)..=(rect.right() - r), t);
        ui.painter().circle_filled(egui::pos2(x, rect.center().y), r - 3.0, Color32::WHITE);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

/// Setting row: title + description on the left, switch on the right. Returns true when toggled.
fn setting_row(ui: &mut egui::Ui, title: &str, desc: &str, desc_color: Color32, on: &mut bool) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        let w = ui.available_width() - 56.0;
        ui.vertical(|ui| {
            ui.set_width(w);
            ui.label(RichText::new(title).strong());
            ui.add(egui::Label::new(RichText::new(desc).size(12.0).color(desc_color)).wrap());
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            changed = switch(ui, on).changed();
        });
    });
    changed
}

fn primary_button(ui: &mut egui::Ui, text: &str, fill: Color32) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(text).color(Color32::WHITE).strong())
            .fill(fill)
            .min_size(egui::vec2(0.0, 32.0)),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Small coloured "pill" badge.
fn pill(ui: &mut egui::Ui, text: &str, color: Color32) {
    egui::Frame::new()
        .fill(color.gamma_multiply(0.18))
        .corner_radius(20.0)
        .inner_margin(egui::Margin::symmetric(10, 4))
        .show(ui, |ui| {
            // the badge sits in a right-to-left header, so add the text first to get "● text"
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.label(RichText::new(text).size(12.5).color(color).strong());
                let (r, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
                ui.painter().circle_filled(r.center(), 4.0, color);
            });
        });
}

// ------------------------------------------------------------------ app ---
pub struct App {
    cfg: Arc<RwLock<Config>>,
    ui: Shared,
    kill: tokio::sync::broadcast::Sender<&'static str>,
    voice: Arc<crate::voice::Voice>,
    /// how many viewers had their microphone on at the last look
    talking: usize,
    /// when a remote click on Talk was refused
    talk_refused: Option<Instant>,
    new_pw: String,
    /// (message, is_error, when) shown under the header for a few seconds
    msg: Option<(String, bool, Instant)>,
    minimize: bool,
    /// text last copied + when, for the "Copied!" confirmation
    copied: Option<(String, Instant)>,
    /// address whose QR code is shown, with its texture
    qr: Option<(String, egui::TextureHandle)>,
    /// Windows lid action on mains power (0 = do nothing), read at start
    #[cfg_attr(not(windows), allow(dead_code))]
    lid_ac: Option<u32>,
    /// starts automatically at login
    autostart: bool,
    /// choices on the first-start setup card: internet, autostart, keep awake
    setup: (bool, bool, bool),
    show_pw: bool,
    change_pw: bool,
    /// also list the less likely same-network addresses (VPN, virtual adapters)
    more_lan: bool,
    /// the AccessNow wordmark for the header
    logo: egui::TextureHandle,
}

// Logo artwork, pre-converted to raw RGBA by the asset script (no image decoder needed).
const WINDOW_ICON: &[u8] = include_bytes!("../assets/window-icon-64.rgba");
const HEADER_LOGO: &[u8] = include_bytes!("../assets/header-logo.rgba");
const HEADER_LOGO_SIZE: [usize; 2] = [349, 64];

pub fn run(cfg: Arc<RwLock<Config>>, ui: Shared, kill: tokio::sync::broadcast::Sender<&'static str>, voice: Arc<crate::voice::Voice>, minimized: bool) -> Result<(), String> {
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("AccessNow")
            // Linux: matches accessnow.desktop, so the desktop shows the right name and icon
            .with_app_id("accessnow")
            .with_inner_size([480.0, 780.0])
            .with_min_inner_size([400.0, 480.0])
            .with_icon(egui::IconData { rgba: WINDOW_ICON.to_vec(), width: 64, height: 64 }),
        ..Default::default()
    };
    eframe::run_native(
        "AccessNow",
        opts,
        Box::new(move |cc| {
            apply_theme(&cc.egui_ctx);
            let logo = cc.egui_ctx.load_texture(
                "logo",
                egui::ColorImage::from_rgba_unmultiplied(HEADER_LOGO_SIZE, HEADER_LOGO),
                egui::TextureOptions::LINEAR,
            );
            Ok(Box::new(App {
                logo,
                cfg,
                ui,
                kill,
                voice,
                talking: 0,
                talk_refused: None,
                new_pw: String::new(),
                msg: None,
                minimize: minimized,
                copied: None,
                qr: None,
                lid_ac: lid_ac(),
                autostart: crate::install::is_installed(),
                setup: (true, true, true),
                show_pw: false,
                change_pw: false,
                more_lan: false,
            }))
        }),
    )
    .map_err(|e| e.to_string())
}

const START_LABEL: &str = if cfg!(windows) { "Start with Windows" } else { "Start when I log in" };

#[cfg(windows)]
fn lid_ac() -> Option<u32> { crate::power::lid_action_ac() }
#[cfg(not(windows))]
fn lid_ac() -> Option<u32> { None }

/// Copy to the system clipboard (arboard first, egui as a fallback).
fn copy_text(ctx: &egui::Context, s: &str) {
    let ok = arboard::Clipboard::new().and_then(|mut c| c.set_text(s.to_string())).is_ok();
    if !ok {
        ctx.copy_text(s.to_string());
    }
}

/// Render `text` as a QR code texture (black on white, with a quiet zone).
fn qr_texture(ctx: &egui::Context, text: &str) -> Option<egui::TextureHandle> {
    let code = qrcode::QrCode::new(text.as_bytes()).ok()?;
    let w = code.width();
    let quiet = 4;
    let n = w + 2 * quiet;
    let colors = code.to_colors();
    let mut rgba = vec![255u8; n * n * 4];
    for y in 0..w {
        for x in 0..w {
            if colors[y * w + x] == qrcode::Color::Dark {
                let i = ((y + quiet) * n + (x + quiet)) * 4;
                rgba[i..i + 3].fill(0);
            }
        }
    }
    let img = egui::ColorImage::from_rgba_unmultiplied([n, n], &rgba);
    Some(ctx.load_texture("qr", img, egui::TextureOptions::NEAREST))
}

fn fmt_since(d: Duration) -> String {
    let m = d.as_secs() / 60;
    if m < 1 { "just now".into() } else if m < 60 { format!("{m} min") } else { format!("{} h {} min", m / 60, m % 60) }
}

impl App {
    fn copy_button(&mut self, ui: &mut egui::Ui, text: &str) {
        let done = matches!(&self.copied, Some((t, at)) if t == text && at.elapsed() < Duration::from_secs(2));
        let label = if done { RichText::new("✔ Copied").color(GREEN) } else { RichText::new("Copy") };
        if ui.button(label).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            copy_text(ui.ctx(), text);
            self.copied = Some((text.to_string(), Instant::now()));
        }
    }

    fn flash(&mut self, text: impl Into<String>, error: bool) {
        self.msg = Some((text.into(), error, Instant::now()));
    }

    /// After a password change: show the new password, and disconnect everyone who got in
    /// with the old one (otherwise they stay connected and it looks like nothing changed).
    fn password_changed(&mut self, r: Result<(), String>) {
        if let Err(e) = r {
            self.flash(e, true);
            return;
        }
        self.show_pw = true;
        let connected = !self.ui.lock().unwrap().sessions.is_empty();
        if connected {
            let _ = self.kill.send("The password was changed on that computer. Connect again with the new password.");
            self.flash("Password changed · everyone connected was disconnected", false);
        } else {
            self.flash("Password changed", false);
        }
    }

    /// Linux on Wayland: the desktop must allow screen sharing (and remote control) through
    /// its own dialog. Shown until that works, with a button to ask again.
    #[cfg(target_os = "linux")]
    fn wayland_card(&mut self, ui: &mut egui::Ui) {
        use crate::wayland::{self, Status};
        if !wayland::active() {
            return;
        }
        let st = wayland::status();
        let (title, desc, button) = match &st {
            Status::Ready { control: true } => return,
            Status::Ready { control: false } => (
                "View only on this desktop",
                "This desktop lets AccessNow show the screen but not use the mouse and keyboard.                  For full control, choose GNOME, KDE Plasma or an \"Xorg\" session on the login screen.".to_string(),
                None,
            ),
            Status::Idle | Status::Asking => (
                "Allow screen sharing",
                "Your desktop is asking whether AccessNow may share this screen and use the mouse and keyboard.                  Choose the screen(s), allow remote control if asked, then press Share.                  Tick \"Remember\" (if shown) so you are not asked again.".to_string(),
                None,
            ),
            Status::Failed(e) => (
                "Screen sharing is off",
                format!("{}. Nobody can see this screen until it is allowed.", e.trim_end_matches('.')),
                Some("Allow screen sharing"),
            ),
        };
        egui::Frame::new()
            .fill(Color32::from_rgb(56, 40, 12))
            .stroke(Stroke::new(1.0, AMBER.gamma_multiply(0.7)))
            .corner_radius(14.0)
            .inner_margin(16.0)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(title).size(16.0).strong());
                ui.add(egui::Label::new(RichText::new(desc).size(12.5).color(MUTED)).wrap());
                if let Some(b) = button {
                    ui.add_space(6.0);
                    if ui.button(b).clicked() {
                        wayland::start();
                    }
                }
            });
        ui.add_space(12.0);
    }

    /// macOS: what is still missing for remote access to work, with buttons that open the
    /// right page of System Settings. Hidden once both permissions are on.
    #[cfg(target_os = "macos")]
    fn mac_permissions_card(&mut self, ui: &mut egui::Ui) {
        let screen = crate::macos::screen_recording_allowed();
        let control = crate::macos::accessibility_allowed();
        if screen && control {
            return;
        }
        egui::Frame::new()
            .fill(Color32::from_rgb(56, 40, 12))
            .stroke(Stroke::new(1.0, AMBER.gamma_multiply(0.7)))
            .corner_radius(14.0)
            .inner_margin(16.0)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new("macOS needs your permission").size(16.0).strong());
                ui.label(RichText::new("Open System Settings, switch AccessNow on, then come back here.").size(12.5).color(MUTED));
                ui.add_space(8.0);
                let row = |ui: &mut egui::Ui, ok: bool, title: &str, desc: &str| -> bool {
                    let mut clicked = false;
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(if ok { "✔" } else { "✖" }).color(if ok { GREEN } else { RED }).size(15.0));
                        ui.vertical(|ui| {
                            ui.label(RichText::new(title).strong());
                            ui.label(RichText::new(desc).size(11.5).color(MUTED));
                        });
                        if !ok {
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                clicked = ui.button("Open settings").clicked();
                            });
                        }
                    });
                    clicked
                };
                if row(ui, screen, "Screen Recording", "So the other device can see this screen") {
                    crate::macos::open_screen_recording_settings();
                }
                ui.add_space(4.0);
                if row(ui, control, "Accessibility", "So the other device can use the mouse and keyboard") {
                    crate::macos::open_accessibility_settings();
                }
                if !screen {
                    ui.add_space(8.0);
                    ui.label(RichText::new("macOS applies Screen Recording after AccessNow restarts.").size(11.5).color(MUTED));
                    if ui.button("Restart AccessNow").clicked() {
                        let _ = self.kill.send("AccessNow is restarting on that computer. Connect again in a few seconds.");
                        crate::agent::stop_tunnel();
                        crate::macos::relaunch();
                    }
                }
            });
        ui.add_space(12.0);
    }

    fn welcome_card(&mut self, ui: &mut egui::Ui) {
        egui::Frame::new()
            .fill(Color32::from_rgb(20, 33, 66))
            .stroke(Stroke::new(1.0, ACCENT.gamma_multiply(0.6)))
            .corner_radius(14.0)
            .inner_margin(16.0)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new("Welcome! Let's set things up").size(17.0).strong());
                ui.label(RichText::new("Choose what you want. You can change all of this later.").size(12.5).color(MUTED));
                ui.add_space(6.0);
                setting_row(ui, "Share on the internet", "Connect from anywhere · free Cloudflare tunnel, no account", MUTED, &mut self.setup.0);
                setting_row(ui, START_LABEL, "Always reachable after a restart", MUTED, &mut self.setup.1);
                setting_row(ui, "Keep this computer awake", "No sleep, and the screen stays on and unlocked, while AccessNow is open", MUTED, &mut self.setup.2);
                ui.add_space(6.0);
                if primary_button(ui, "  Finish setup  ", ACCENT).clicked() {
                    if self.setup.1 && !self.autostart {
                        match crate::install::set_autostart(true) {
                            Ok(()) => self.autostart = true,
                            Err(e) => self.flash(e, true),
                        }
                    }
                    let mut c = self.cfg.write().unwrap();
                    c.tunnel = self.setup.0;
                    c.keep_awake = self.setup.2;
                    c.setup_done = true;
                    c.save();
                }
            });
        ui.add_space(12.0);
    }

    fn access_card(&mut self, ui: &mut egui::Ui, id: &str, password: &str) {
        card(ui, "Your access", |ui| {
            ui.label(RichText::new("ID").size(12.0).color(MUTED));
            ui.horizontal(|ui| {
                ui.label(RichText::new(pretty_id(id)).size(30.0).strong().monospace());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| self.copy_button(ui, id));
            });
            ui.add_space(4.0);
            ui.label(RichText::new("Password").size(12.0).color(MUTED));
            ui.horizontal(|ui| {
                let shown = if self.show_pw { password.to_string() } else { "•".repeat(password.chars().count().max(8)) };
                ui.label(RichText::new(shown).size(22.0).strong().monospace());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    self.copy_button(ui, password);
                    if ui.button(if self.show_pw { "Hide" } else { "Show" }).clicked() {
                        self.show_pw = !self.show_pw;
                    }
                });
            });
            ui.horizontal(|ui| {
                if ui.button("New random password").on_hover_text("Anyone connected is disconnected and must use the new password").clicked() {
                    let r = self.cfg.write().unwrap().set_password(&random_password());
                    self.password_changed(r);
                }
                if ui.button(if self.change_pw { "Cancel" } else { "Set my own…" }).clicked() {
                    self.change_pw = !self.change_pw;
                    self.new_pw.clear();
                }
            });
            if self.change_pw {
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.new_pw).hint_text("new password").password(true).desired_width(200.0));
                    if primary_button(ui, "Save", ACCENT).clicked() {
                        let r = self.cfg.write().unwrap().set_password(&self.new_pw);
                        if r.is_ok() {
                            self.new_pw.clear();
                            self.change_pw = false;
                        }
                        self.password_changed(r);
                    }
                });
            }
        });
    }

    fn connect_card(&mut self, ui: &mut egui::Ui, state: &crate::agent::UiState, id: &str) {
        card(ui, "Connect from another device", |ui| {
            let builtin = state.relay_url.contains("127.0.0.1");
            if builtin {
                let mut on = self.cfg.read().unwrap().tunnel;
                let (desc, col) = match (on, state.tunnel.as_str()) {
                    (false, _) => ("Off · only devices on the same Wi-Fi can connect", MUTED),
                    (true, "on") => ("On · reachable from anywhere", GREEN),
                    (true, "error") => ("Couldn't start · check the internet connection, retrying…", RED),
                    (true, _) => ("Starting… (a few seconds)", AMBER),
                };
                if setting_row(ui, "Share on the internet", desc, col, &mut on) {
                    let mut c = self.cfg.write().unwrap();
                    c.tunnel = on;
                    c.save();
                }
                ui.label(RichText::new("Free Cloudflare tunnel · no account, no card, no cost").size(11.5).color(MUTED));
                ui.add_space(4.0);
            }

            let mut rows: Vec<(&str, String)> = Vec::new();
            if let Some(p) = &state.public_url { rows.push(("Anywhere (internet)", p.clone())); }
            if !builtin { rows.push(("Relay", state.relay_url.clone())); }
            // home routers almost always use 192.168.x.x; VPN / virtual adapters (10.x, 172.x) go under "More"
            let mut lan = state.lan.clone();
            lan.sort_by_key(|u| if u.contains("://192.168.") { 0 } else if u.contains("://10.") { 1 } else { 2 });
            let extra = lan.len().saturating_sub(1);
            for (i, u) in lan.into_iter().enumerate() {
                if i == 0 || self.more_lan { rows.push(("Same Wi-Fi", u)); }
            }
            if rows.is_empty() {
                ui.label(RichText::new("Getting addresses ready…").color(MUTED));
            }
            ui.label(RichText::new("Open one of these in any browser (or scan the QR code), then enter the ID and password.").size(12.5).color(MUTED));
            for (tag, url) in rows {
                let full = format!("{url}/?id={id}");
                let showing = self.qr.as_ref().is_some_and(|(t, _)| *t == full);
                egui::Frame::new()
                    .fill(INSET)
                    .corner_radius(10.0)
                    .inner_margin(10.0)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        let tag_col = if tag.starts_with("Anywhere") { GREEN } else { ACCENT_SOFT };
                        ui.label(RichText::new(tag).size(12.0).color(tag_col).strong());
                        ui.add(egui::Label::new(RichText::new(&full).monospace().size(13.0).color(ACCENT_SOFT)).wrap());
                        ui.horizontal(|ui| {
                            self.copy_button(ui, &full);
                            if ui.button(if showing { "Hide QR" } else { "QR code" })
                                .on_hover_text("Scan with your phone camera to open this address")
                                .clicked()
                            {
                                self.qr = if showing { None } else { qr_texture(ui.ctx(), &full).map(|t| (full.clone(), t)) };
                            }
                            if ui.button("Open").clicked() {
                                ui.ctx().open_url(egui::OpenUrl::new_tab(&full));
                            }
                        });
                        if let Some((t, tex)) = &self.qr {
                            if *t == full {
                                ui.vertical_centered(|ui| {
                                    egui::Frame::new().fill(Color32::WHITE).corner_radius(10.0).inner_margin(6.0).show(ui, |ui| {
                                        ui.add(egui::Image::new((tex.id(), egui::vec2(220.0, 220.0))));
                                    });
                                });
                            }
                        }
                    });
            }
            if extra > 0 {
                let label = if self.more_lan { "Fewer addresses".to_string() } else { format!("More addresses ({extra})") };
                if ui.add(egui::Button::new(RichText::new(label).size(12.5).color(MUTED)).frame(false)).clicked() {
                    self.more_lan = !self.more_lan;
                }
            }
        });
    }

    /// Talk with the viewers. Their microphone is heard here; this one is only turned on here.
    /// Above the scrolling part, so that "your microphone is on" is always in sight.
    fn voice_card(&mut self, ui: &mut egui::Ui, state: &crate::agent::UiState) {
        let mic = self.voice.mic_on();
        let talking = state.talking.len();
        if talking > std::mem::replace(&mut self.talking, talking) {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(egui::UserAttentionType::Informational));
        }
        if !crate::voice::SUPPORTED || state.sessions.is_empty() {
            return;
        }
        let refused = self.talk_refused.is_some_and(|t| t.elapsed() < Duration::from_secs(5));
        let (txt, col) = match (&state.mic_error, mic) {
            (Some(e), true) => (format!("Your microphone does not work · {e}"), RED),
            (_, true) => ("Your microphone is ON · everyone connected hears this room".to_string(), RED),
            _ if refused => ("The microphone can only be turned on at this computer, not remotely".to_string(), AMBER),
            _ if talking > 0 => ("They are talking to you · press Talk to answer".to_string(), GREEN),
            _ => ("Your microphone is off".to_string(), MUTED),
        };
        card(ui, "Voice call", |ui| {
            ui.horizontal(|ui| {
                let w = ui.available_width() - 96.0;
                ui.vertical(|ui| {
                    ui.set_width(w);
                    ui.add(egui::Label::new(RichText::new(txt).color(col).strong()).wrap());
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if mic {
                        if primary_button(ui, " Stop ", Color32::from_rgb(185, 28, 28)).clicked() {
                            self.voice.set_mic(false);
                        }
                    } else if primary_button(ui, " Talk ", ACCENT).clicked() {
                        // a viewer with remote control must not be able to listen in by clicking here
                        if crate::input::pressed_remotely() {
                            self.talk_refused = Some(Instant::now());
                        } else {
                            self.talk_refused = None;
                            self.voice.set_mic(true);
                        }
                    }
                });
            });
        });
        ui.add_space(12.0);
    }

    fn sessions_card(&mut self, ui: &mut egui::Ui, state: &crate::agent::UiState) {
        card(ui, "Connected now", |ui| {
            if state.sessions.is_empty() {
                ui.label(RichText::new("Nobody is connected.").color(MUTED));
                return;
            }
            ui.label(RichText::new(format!("{} device(s) can see this screen", state.sessions.len())).color(AMBER).strong());
            for (_, ip, since) in &state.sessions {
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
                    ui.painter().circle_filled(r.center(), 4.0, GREEN);
                    ui.label(RichText::new(ip).monospace());
                    ui.label(RichText::new(format!("· {}", fmt_since(since.elapsed()))).color(MUTED));
                });
            }
            ui.add_space(4.0);
            if primary_button(ui, "Disconnect everyone", Color32::from_rgb(185, 28, 28)).clicked() {
                let _ = self.kill.send("You were disconnected by that computer.");
            }
        });
    }

    fn settings_card(&mut self, ui: &mut egui::Ui, state: &crate::agent::UiState, allow: bool) {
        card(ui, "Settings", |ui| {
            let mut a = allow;
            let (desc, col) = if allow {
                ("On · viewers can use the mouse and keyboard", GREEN)
            } else {
                ("Off · viewers can only watch", AMBER)
            };
            if setting_row(ui, "Allow remote control", desc, col, &mut a) {
                let mut c = self.cfg.write().unwrap();
                c.allow_control = a;
                c.save();
            }
            ui.separator();

            let mut clip = self.cfg.read().unwrap().clipboard;
            let (desc, col) = if clip {
                ("On · copy here, paste on the other device and back (Ctrl+C / Ctrl+V)", GREEN)
            } else {
                ("Off · viewers can't read or change this computer's clipboard", AMBER)
            };
            if setting_row(ui, "Share clipboard", desc, col, &mut clip) {
                let mut c = self.cfg.write().unwrap();
                c.clipboard = clip;
                c.save();
            }
            ui.separator();

            let mut sound = self.cfg.read().unwrap().sound;
            let (desc, col) = match (&state.sound_error, sound) {
                (Some(e), true) => (format!("Not working · {e}"), RED),
                (_, true) => ("On · viewers hear what this computer plays (not the microphone)".to_string(), GREEN),
                (_, false) => ("Off · viewers see the screen without sound".to_string(), MUTED),
            };
            if setting_row(ui, "Share sound", &desc, col, &mut sound) {
                let mut c = self.cfg.write().unwrap();
                c.sound = sound;
                c.save();
            }
            ui.separator();

            if crate::voice::SUPPORTED {
                let mut voice = self.cfg.read().unwrap().voice;
                let (desc, col) = if voice {
                    ("On · viewers can talk through these speakers. Your microphone stays off until you press Talk", GREEN)
                } else {
                    ("Off · viewers can't talk through these speakers", MUTED)
                };
                if setting_row(ui, "Voice call", desc, col, &mut voice) {
                    let mut c = self.cfg.write().unwrap();
                    c.voice = voice;
                    c.save();
                }
                ui.separator();
            }

            let mut auto = self.autostart;
            if setting_row(ui, START_LABEL, "Open AccessNow automatically (minimized) when you log in", MUTED, &mut auto) {
                match crate::install::set_autostart(auto) {
                    Ok(()) => self.autostart = crate::install::is_installed(),
                    Err(e) => self.flash(e, true),
                }
            }
            ui.separator();

            let mut awake = self.cfg.read().unwrap().keep_awake;
            if setting_row(ui, "Keep this computer awake", "No sleep while AccessNow is open", MUTED, &mut awake) {
                let mut c = self.cfg.write().unwrap();
                c.keep_awake = awake;
                c.save();
            }
            if awake {
                ui.separator();
                let mut screen_on = self.cfg.read().unwrap().screen_on;
                if setting_row(ui, "Keep the screen on and unlocked", "Off: the screen may turn off and lock while nobody is connected", MUTED, &mut screen_on) {
                    let mut c = self.cfg.write().unwrap();
                    c.screen_on = screen_on;
                    c.save();
                }
            }

            #[cfg(windows)]
            if let Some(v) = self.lid_ac {
                ui.separator();
                let mut lid = v == 0;
                if setting_row(ui, "Keep working with the lid closed", "Only while plugged in; on battery the laptop still sleeps", MUTED, &mut lid) {
                    match crate::power::set_lid_action_ac(if lid { 0 } else { 1 }) {
                        Ok(()) => self.lid_ac = crate::power::lid_action_ac(),
                        Err(e) => self.flash(e, true),
                    }
                }
            }
        });
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        ui.ctx().request_repaint_after(Duration::from_millis(400));
        if std::mem::take(&mut self.minimize) {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        }
        let state = self.ui.lock().unwrap().clone();
        let (id, password, allow, setup_done) = {
            let c = self.cfg.read().unwrap();
            (c.id.clone(), c.password.clone(), c.allow_control, c.setup_done)
        };
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BG).inner_margin(egui::Margin::symmetric(16, 12)))
            .show(ui, |ui| {
                self.voice_card(ui, &state);
                egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    // ---- header
                    ui.horizontal(|ui| {
                        let h = 30.0;
                        let w = h * HEADER_LOGO_SIZE[0] as f32 / HEADER_LOGO_SIZE[1] as f32;
                        ui.add(egui::Image::new((self.logo.id(), egui::vec2(w, h))));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let (txt, col) = match state.status.as_str() {
                                _ if self.voice.mic_on() => ("Microphone on", RED),
                                "online" if !state.sessions.is_empty() => ("In use", AMBER),
                                "online" => ("Ready", GREEN),
                                "offline" => ("Offline · retrying", AMBER),
                                "error" => ("Error", RED),
                                _ => ("Starting…", MUTED),
                            };
                            pill(ui, txt, col);
                        });
                    });
                    ui.label(RichText::new("See and control this computer from your phone or another laptop.").size(12.5).color(MUTED));
                    if state.status == "error" && !state.detail.is_empty() {
                        ui.label(RichText::new(&state.detail).color(RED).size(12.5));
                    }
                    if let Some((m, err, at)) = &self.msg {
                        if at.elapsed() < Duration::from_secs(4) {
                            ui.label(RichText::new(m).color(if *err { RED } else { GREEN }).size(12.5));
                        }
                    }
                    ui.add_space(10.0);

                    #[cfg(target_os = "macos")]
                    self.mac_permissions_card(ui);
                    #[cfg(target_os = "linux")]
                    self.wayland_card(ui);
                    if !setup_done {
                        self.welcome_card(ui);
                    }
                    self.access_card(ui, &id, &password);
                    ui.add_space(12.0);
                    self.connect_card(ui, &state, &id);
                    ui.add_space(12.0);
                    self.sessions_card(ui, &state);
                    ui.add_space(12.0);
                    self.settings_card(ui, &state, allow);
                    ui.add_space(10.0);
                    ui.add(egui::Label::new(
                        RichText::new("Closing this window stops sharing completely: nobody can see or control this computer until you open AccessNow again.")
                            .size(11.5)
                            .color(MUTED),
                    ).wrap());
                    ui.add_space(6.0);
                });
            });
    }
}
