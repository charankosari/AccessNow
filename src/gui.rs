//! Desktop window for the host: ID, password, how to connect, who is connected, settings.
use eframe::egui::{self, Color32, CornerRadius, FontFamily, FontId, RichText, Stroke, TextStyle};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use crate::agent::Shared;
use crate::config::{pretty_id, random_password, Config};

// ---------------------------------------------------------------- theme ---
// Charcoal and off-white, like the logo and the website. Colour is kept for things that need
// attention: green = reachable, amber = someone is connected, red = a problem or a live microphone.
const BG: Color32 = Color32::from_rgb(14, 14, 14);
const CARD: Color32 = Color32::from_rgb(23, 24, 24);
const INSET: Color32 = Color32::from_rgb(12, 12, 12);
const BORDER: Color32 = Color32::from_rgb(43, 44, 44);
const TEXT: Color32 = Color32::from_rgb(242, 244, 243);
const MUTED: Color32 = Color32::from_rgb(154, 157, 156);
const INK: Color32 = Color32::from_rgb(14, 14, 14);
const GREEN: Color32 = Color32::from_rgb(74, 201, 126);
const AMBER: Color32 = Color32::from_rgb(240, 176, 72);
const RED: Color32 = Color32::from_rgb(244, 104, 96);
const DANGER: Color32 = Color32::from_rgb(176, 42, 36);
const BTN: Color32 = Color32::from_rgb(40, 41, 41);
const BTN_HOVER: Color32 = Color32::from_rgb(54, 56, 55);

/// Space between cards.
const GAP: f32 = 12.0;
/// The content never gets wider than this, also in a maximized window.
const COLUMN: f32 = 520.0;

fn semi_family() -> FontFamily {
    FontFamily::Name("semibold".into())
}

/// Text in the semibold font (egui's own `strong()` only changes the colour).
fn semi(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).font(FontId::new(size, semi_family()))
}

fn small(text: impl Into<String>) -> RichText {
    RichText::new(text).size(13.0).color(MUTED)
}

fn load_fonts(ctx: &egui::Context) {
    let mut f = egui::FontDefinitions::default();
    for (name, data) in [
        ("geist", &include_bytes!("../assets/fonts/Geist-Regular.ttf")[..]),
        ("geist-semibold", &include_bytes!("../assets/fonts/Geist-SemiBold.ttf")[..]),
        ("geist-mono", &include_bytes!("../assets/fonts/GeistMono-Medium.ttf")[..]),
    ] {
        f.font_data.insert(name.into(), Arc::new(egui::FontData::from_static(data)));
    }
    // egui's own fonts stay behind ours for characters Geist doesn't have
    let fallback = f.families[&FontFamily::Proportional].clone();
    f.families.insert(semi_family(), [vec!["geist-semibold".to_string()], fallback].concat());
    f.families.get_mut(&FontFamily::Proportional).unwrap().insert(0, "geist".into());
    f.families.get_mut(&FontFamily::Monospace).unwrap().insert(0, "geist-mono".into());
    ctx.set_fonts(f);
}

fn apply_theme(ctx: &egui::Context) {
    load_fonts(ctx);
    ctx.set_theme(egui::Theme::Dark);
    ctx.style_mut_of(egui::Theme::Dark, |s| {
        s.visuals = egui::Visuals::dark();
        let v = &mut s.visuals;
        v.panel_fill = BG;
        v.window_fill = CARD;
        v.extreme_bg_color = INSET;
        v.hyperlink_color = TEXT;
        v.override_text_color = Some(TEXT);
        v.selection.bg_fill = Color32::from_rgb(82, 85, 84);
        v.selection.stroke = Stroke::new(1.0, TEXT);
        for (w, fill) in [
            (&mut v.widgets.noninteractive, CARD),
            (&mut v.widgets.inactive, BTN),
            (&mut v.widgets.hovered, BTN_HOVER),
            (&mut v.widgets.active, BTN_HOVER),
            (&mut v.widgets.open, BTN_HOVER),
        ] {
            w.corner_radius = CornerRadius::same(8);
            w.weak_bg_fill = fill;
            w.expansion = 0.0;
        }
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
        v.widgets.inactive.bg_stroke = Stroke::NONE;
        v.widgets.hovered.bg_stroke = Stroke::NONE;
        v.widgets.active.bg_stroke = Stroke::new(1.0, MUTED);

        s.spacing.item_spacing = egui::vec2(8.0, 6.0);
        s.spacing.button_padding = egui::vec2(12.0, 6.0);
        s.spacing.interact_size.y = 32.0;
        s.text_styles.insert(TextStyle::Heading, FontId::new(20.0, semi_family()));
        s.text_styles.insert(TextStyle::Body, FontId::proportional(14.5));
        s.text_styles.insert(TextStyle::Button, FontId::proportional(14.0));
        s.text_styles.insert(TextStyle::Small, FontId::proportional(12.5));
        s.text_styles.insert(TextStyle::Monospace, FontId::monospace(13.5));
    });
}

fn boxed<R>(ui: &mut egui::Ui, fill: Color32, border: Color32, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0, border))
        .corner_radius(14.0)
        .inner_margin(16.0)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// A rounded card with a title.
fn card<R>(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    boxed(ui, CARD, BORDER, |ui| {
        if !title.is_empty() {
            ui.label(semi(title, 15.5));
            ui.add_space(6.0);
        }
        add(ui)
    })
}

/// Something the user has to do before remote access works.
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn notice(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui)) {
    boxed(ui, Color32::from_rgb(38, 31, 18), AMBER.gamma_multiply(0.5), |ui| {
        ui.label(semi(title, 15.5));
        add(ui);
    });
    ui.add_space(GAP);
}

fn divider(ui: &mut egui::Ui) {
    ui.add_space(4.0);
    let (r, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 1.0), egui::Sense::hover());
    ui.painter().rect_filled(r, 0.0, BORDER);
    ui.add_space(4.0);
}

fn dot(ui: &mut egui::Ui, color: Color32) {
    let (r, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
    ui.painter().circle_filled(r.center(), 4.0, color);
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

/// Setting: title + description on the left, switch on the right. The whole row can be
/// clicked. Returns true when toggled.
fn setting_row(ui: &mut egui::Ui, title: &str, desc: &str, desc_color: Color32, on: &mut bool) -> bool {
    let id = ui.scope_id().with(title);
    let mut knob = egui::Rect::NOTHING;
    let row = ui.horizontal(|ui| {
        let w = ui.available_width() - 56.0;
        ui.vertical(|ui| {
            ui.set_width(w);
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(title);
            ui.add(egui::Label::new(RichText::new(desc).size(12.5).color(desc_color)).wrap());
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            knob = ui.allocate_exact_size(egui::vec2(40.0, 22.0), egui::Sense::hover()).0;
        });
    });
    let resp = ui.interact(row.response.rect, id, egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    if resp.clicked() {
        *on = !*on;
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Switch, true, *on, title));
    let t = ui.ctx().animate_bool(id, *on);
    let off = if resp.hovered() { Color32::from_rgb(84, 87, 86) } else { Color32::from_rgb(66, 68, 67) };
    let r = knob.height() / 2.0;
    let p = ui.painter();
    p.rect_filled(knob, r, lerp_color(off, TEXT, t));
    let x = egui::lerp((knob.left() + r)..=(knob.right() - r), t);
    p.circle_filled(egui::pos2(x, knob.center().y), r - 3.0, lerp_color(TEXT, INK, t));
    if resp.has_focus() {
        p.rect_stroke(knob.expand(3.0), r + 3.0, Stroke::new(1.5, TEXT), egui::StrokeKind::Outside);
    }
    resp.clicked()
}

/// Two or more choices side by side, one selected.
fn segmented(ui: &mut egui::Ui, id: &str, items: &[&str], selected: usize) -> Option<usize> {
    let mut picked = None;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 38.0), egui::Sense::hover());
    ui.painter().rect(rect, 10.0, INSET, Stroke::new(1.0, BORDER), egui::StrokeKind::Inside);
    let inner = rect.shrink(4.0);
    let w = inner.width() / items.len() as f32;
    for (i, text) in items.iter().enumerate() {
        let r = egui::Rect::from_min_size(inner.min + egui::vec2(w * i as f32, 0.0), egui::vec2(w, inner.height()));
        let resp = ui.interact(r, ui.scope_id().with((id, i)), egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, i == selected, *text));
        if i == selected {
            ui.painter().rect_filled(r, 7.0, BTN);
        }
        if resp.has_focus() {
            ui.painter().rect_stroke(r, 7.0, Stroke::new(1.5, TEXT), egui::StrokeKind::Inside);
        }
        let color = if i == selected || resp.hovered() { TEXT } else { MUTED };
        ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, text, FontId::new(14.0, semi_family()), color);
        if resp.clicked() {
            picked = Some(i);
        }
    }
    picked
}

fn filled_button(ui: &mut egui::Ui, text: &str, fill: Color32, color: Color32) -> egui::Response {
    ui.add(egui::Button::new(semi(text, 14.0).color(color)).fill(fill).min_size(egui::vec2(0.0, 34.0)))
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// The one main action of a card.
fn primary_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    filled_button(ui, text, TEXT, INK)
}

fn danger_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    filled_button(ui, text, DANGER, Color32::WHITE)
}

fn button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    ui.button(text).on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A quiet action: underlined text without a frame.
fn text_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    ui.add(egui::Label::new(RichText::new(text).size(13.0).color(MUTED).underline()).selectable(false).sense(egui::Sense::click()))
        .on_hover_cursor(egui::CursorIcon::PointingHand)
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
    /// (message, is_error, when) shown at the bottom for a few seconds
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
    /// the Settings tab is open (instead of Connect)
    settings: bool,
    /// Anywhere (true) or Same Wi-Fi (false); None = Anywhere if internet sharing is on
    anywhere: Option<bool>,
    /// which same-network address is shown, and whether the list of all of them is open
    lan_pick: usize,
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
            .with_inner_size([460.0, 720.0])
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
                settings: false,
                anywhere: None,
                lan_pick: 0,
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
    fn copy_button(&mut self, ui: &mut egui::Ui, label: &str, text: &str) {
        let done = matches!(&self.copied, Some((t, at)) if t == text && at.elapsed() < Duration::from_secs(2));
        let shown = if done { RichText::new("Copied").color(GREEN) } else { RichText::new(label) };
        if ui.button(shown).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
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
                "This desktop lets AccessNow show the screen but not use the mouse and keyboard. For full control, choose GNOME, KDE Plasma or an \"Xorg\" session on the login screen.".to_string(),
                None,
            ),
            Status::Idle | Status::Asking => (
                "Allow screen sharing",
                "Your desktop is asking whether AccessNow may share this screen and use the mouse and keyboard. Choose the screen(s), allow remote control if asked, then press Share. Tick \"Remember\" (if shown) so you are not asked again.".to_string(),
                None,
            ),
            Status::Failed(e) => (
                "Screen sharing is off",
                format!("{}. Nobody can see this screen until it is allowed.", e.trim_end_matches('.')),
                Some("Allow screen sharing"),
            ),
        };
        notice(ui, title, |ui| {
            ui.add(egui::Label::new(small(desc)).wrap());
            if let Some(b) = button {
                ui.add_space(6.0);
                if primary_button(ui, b).clicked() {
                    wayland::start();
                }
            }
        });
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
        notice(ui, "macOS needs your permission", |ui| {
            ui.add(egui::Label::new(small("Open System Settings, switch AccessNow on, then come back here.")).wrap());
            ui.add_space(8.0);
            let row = |ui: &mut egui::Ui, ok: bool, title: &str, desc: &str| -> bool {
                let mut clicked = false;
                ui.horizontal(|ui| {
                    dot(ui, if ok { GREEN } else { RED });
                    let w = ui.available_width() - 130.0;
                    ui.vertical(|ui| {
                        ui.set_width(w);
                        ui.label(title);
                        ui.add(egui::Label::new(RichText::new(desc).size(12.5).color(MUTED)).wrap());
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ok {
                            ui.label(RichText::new("Allowed").color(GREEN));
                        } else {
                            clicked = button(ui, "Open settings").clicked();
                        }
                    });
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
                ui.add(egui::Label::new(small("macOS applies Screen Recording after AccessNow restarts.")).wrap());
                if button(ui, "Restart AccessNow").clicked() {
                    let _ = self.kill.send("AccessNow is restarting on that computer. Connect again in a few seconds.");
                    crate::agent::stop_tunnel();
                    crate::macos::relaunch();
                }
            }
        });
    }

    fn welcome_card(&mut self, ui: &mut egui::Ui) {
        card(ui, "", |ui| {
            ui.label(semi("Set up this computer", 20.0));
            ui.add(egui::Label::new(small("Choose how you want to reach it. You can change this later in Settings.")).wrap());
            ui.add_space(12.0);
            setting_row(ui, "Share on the internet", "Connect from anywhere. Free through Cloudflare, no account", MUTED, &mut self.setup.0);
            divider(ui);
            setting_row(ui, START_LABEL, "Always reachable after a restart", MUTED, &mut self.setup.1);
            divider(ui);
            setting_row(ui, "Keep this computer awake", "No sleep, and the screen stays on and unlocked, while AccessNow is open", MUTED, &mut self.setup.2);
            ui.add_space(14.0);
            if primary_button(ui, "Finish setup").clicked() {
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
    }

    fn access_card(&mut self, ui: &mut egui::Ui, id: &str, password: &str) {
        card(ui, "Then enter the ID and password", |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.label(small("ID"));
                    ui.label(RichText::new(pretty_id(id)).monospace().size(26.0));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| self.copy_button(ui, "Copy", id));
            });
            divider(ui);
            ui.horizontal(|ui| {
                // a long password of one's own must not push the buttons out of the window
                let w = (ui.available_width() - 150.0).max(80.0);
                ui.vertical(|ui| {
                    ui.set_max_width(w);
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.label(small("Password"));
                    let shown = if self.show_pw { password.to_string() } else { "•".repeat(password.chars().count().clamp(8, 14)) };
                    ui.add(egui::Label::new(RichText::new(shown).monospace().size(20.0)).truncate());
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    self.copy_button(ui, "Copy", password);
                    if button(ui, if self.show_pw { "Hide" } else { "Show" }).clicked() {
                        self.show_pw = !self.show_pw;
                    }
                });
            });
            ui.add_space(4.0);
            let toggled = text_button(ui, if self.change_pw { "Cancel" } else { "Change password" }).clicked();
            if toggled {
                self.change_pw = !self.change_pw;
                self.new_pw.clear();
            }
            if self.change_pw {
                ui.add_space(4.0);
                ui.add(egui::Label::new(small("Anyone connected is disconnected and needs the new password.")).wrap());
                ui.horizontal(|ui| {
                    let w = (ui.available_width() - 80.0).max(80.0);
                    let field = ui.add(
                        egui::TextEdit::singleline(&mut self.new_pw)
                            .hint_text("Type a new password")
                            .password(true)
                            .margin(egui::Margin::symmetric(10, 8))
                            .desired_width(w - 20.0),
                    );
                    if toggled {
                        field.request_focus();
                    }
                    let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if primary_button(ui, "Save").clicked() || enter {
                        let r = self.cfg.write().unwrap().set_password(&self.new_pw);
                        if r.is_ok() {
                            self.new_pw.clear();
                            self.change_pw = false;
                        }
                        self.password_changed(r);
                    }
                });
                let random = button(ui, "Use a random password");
                if toggled {
                    // the form may have opened below the visible part
                    random.scroll_to_me(None);
                }
                if random.clicked() {
                    let r = self.cfg.write().unwrap().set_password(&random_password());
                    self.new_pw.clear();
                    self.change_pw = false;
                    self.password_changed(r);
                }
            }
        });
    }

    /// QR code on the left; the same address to copy or open on the right.
    fn address(&mut self, ui: &mut egui::Ui, url: &str, id: &str) {
        const QR: f32 = 156.0;
        let full = format!("{url}/?id={id}");
        if !self.qr.as_ref().is_some_and(|(t, _)| *t == full) {
            self.qr = qr_texture(ui.ctx(), &full).map(|t| (full.clone(), t));
        }
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 16.0;
            if let Some((_, tex)) = &self.qr {
                ui.add(egui::Image::new((tex.id(), egui::vec2(QR, QR))).corner_radius(10.0).alt_text("QR code of the address"));
            }
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.label(semi("Scan with your phone", 14.5));
                ui.add(egui::Label::new(small("or open this in any browser:")).wrap());
                ui.add_space(2.0);
                ui.add(egui::Label::new(RichText::new(url).monospace().size(12.5)).wrap());
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    self.copy_button(ui, "Copy link", &full);
                    if button(ui, "Open").clicked() {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(&full));
                    }
                });
            });
        });
    }

    fn connect_card(&mut self, ui: &mut egui::Ui, state: &crate::agent::UiState, id: &str) {
        card(ui, "Connect from another device", |ui| {
            let builtin = state.relay_url.is_empty() || state.relay_url.contains("127.0.0.1");
            if !builtin {
                self.address(ui, state.public_url.as_deref().unwrap_or(&state.relay_url), id);
                return;
            }
            let tunnel = self.cfg.read().unwrap().tunnel;
            let anywhere = self.anywhere.unwrap_or(tunnel);
            if let Some(i) = segmented(ui, "place", &["Anywhere", "Same Wi-Fi"], if anywhere { 0 } else { 1 }) {
                self.anywhere = Some(i == 0);
            }
            ui.add_space(8.0);
            if anywhere {
                self.anywhere_pane(ui, state, id, tunnel);
            } else {
                self.lan_pane(ui, state, id);
            }
        });
    }

    fn anywhere_pane(&mut self, ui: &mut egui::Ui, state: &crate::agent::UiState, id: &str, tunnel: bool) {
        if !tunnel {
            ui.label("Internet sharing is off");
            ui.add(egui::Label::new(small("Turn it on to connect from anywhere, not only this Wi-Fi. It's free, through Cloudflare, with no account.")).wrap());
            ui.add_space(8.0);
            if primary_button(ui, "Turn on").clicked() {
                let mut c = self.cfg.write().unwrap();
                c.tunnel = true;
                c.save();
            }
            return;
        }
        match (&state.public_url, state.tunnel.as_str()) {
            (_, "error") => {
                ui.label(RichText::new("Couldn't get an internet address").color(RED));
                ui.add(egui::Label::new(small("Check this computer's internet connection. AccessNow keeps trying.")).wrap());
            }
            (Some(url), _) => self.address(ui, url, id),
            _ => {
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new().size(16.0).color(MUTED));
                    ui.label("Getting your address…");
                });
                ui.label(small("This takes a few seconds."));
            }
        }
    }

    fn lan_pane(&mut self, ui: &mut egui::Ui, state: &crate::agent::UiState, id: &str) {
        // home routers almost always use 192.168.x.x; VPN / virtual adapters (10.x, 172.x) come after
        let mut lan = state.lan.clone();
        lan.sort_by_key(|u| if u.contains("://192.168.") { 0 } else if u.contains("://10.") { 1 } else { 2 });
        let Some(url) = lan.get(self.lan_pick).or(lan.first()).cloned() else {
            ui.label("No network found");
            ui.add(egui::Label::new(small("Connect this computer to Wi-Fi or a cable, then restart AccessNow.")).wrap());
            return;
        };
        self.address(ui, &url, id);
        if lan.len() < 2 {
            return;
        }
        ui.add_space(4.0);
        if text_button(ui, if self.more_lan { "Hide other addresses" } else { "Doesn't open? Try another address" }).clicked() {
            self.more_lan = !self.more_lan;
        }
        if self.more_lan {
            for (i, u) in lan.iter().enumerate() {
                if ui.selectable_label(*u == url, RichText::new(u).monospace().size(12.5)).clicked() {
                    self.lan_pick = i;
                }
            }
        }
    }

    /// Who can see this screen right now, and the voice call with them. Above the tabs and the
    /// scrolling part, so that this and "your microphone is on" are always in sight.
    /// Viewers' microphones are heard here; this one is only turned on here.
    fn sessions_card(&mut self, ui: &mut egui::Ui, state: &crate::agent::UiState) {
        let mic = self.voice.mic_on();
        let talking = state.talking.len();
        if talking > std::mem::replace(&mut self.talking, talking) {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(egui::UserAttentionType::Informational));
        }
        let n = state.sessions.len();
        if n == 0 {
            return;
        }
        boxed(ui, CARD, if mic { RED } else { AMBER }.gamma_multiply(0.6), |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.label(semi(if n == 1 { "1 device can see this screen".to_string() } else { format!("{n} devices can see this screen") }, 14.5));
                    for (_, ip, since) in state.sessions.iter().take(3) {
                        ui.label(small(format!("{ip}  ·  {}", fmt_since(since.elapsed()))));
                    }
                    if n > 3 {
                        ui.label(small(format!("and {} more", n - 3)));
                    }
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if danger_button(ui, "Disconnect").on_hover_text("Disconnects everyone").clicked() {
                        let _ = self.kill.send("You were disconnected by that computer.");
                    }
                });
            });
            if !crate::voice::SUPPORTED {
                return;
            }
            divider(ui);
            let refused = self.talk_refused.is_some_and(|t| t.elapsed() < Duration::from_secs(5));
            let (txt, col) = match (&state.mic_error, mic) {
                (Some(e), true) => (format!("Your microphone doesn't work: {e}"), RED),
                (_, true) => ("Your microphone is on. Everyone connected hears this room.".to_string(), RED),
                _ if refused => ("The microphone can only be turned on at this computer, not remotely.".to_string(), AMBER),
                _ if talking > 0 => ("They are talking to you. Press Talk to answer.".to_string(), GREEN),
                _ => ("Your microphone is off".to_string(), MUTED),
            };
            ui.horizontal(|ui| {
                let w = ui.available_width() - 120.0;
                ui.vertical(|ui| {
                    ui.set_width(w);
                    // one line of text: in the middle of the button's height
                    let text = ui.painter().layout(txt, FontId::proportional(13.0), col, w);
                    ui.add_space(((32.0 - text.size().y) / 2.0).max(0.0));
                    ui.add(egui::Label::new(text));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if mic {
                        if danger_button(ui, "Stop talking").clicked() {
                            self.voice.set_mic(false);
                        }
                    } else if button(ui, "Talk").clicked() {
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
        ui.add_space(GAP);
    }

    /// A switch that is stored in the config. `get` picks the field.
    fn cfg_row(&mut self, ui: &mut egui::Ui, title: &str, desc: &str, col: Color32, get: fn(&mut Config) -> &mut bool) {
        let mut on = *get(&mut self.cfg.write().unwrap());
        if setting_row(ui, title, desc, col, &mut on) {
            let mut c = self.cfg.write().unwrap();
            *get(&mut c) = on;
            c.save();
        }
    }

    fn settings_tab(&mut self, ui: &mut egui::Ui, state: &crate::agent::UiState) {
        let c = self.cfg.read().unwrap().clone();
        card(ui, "What viewers can do", |ui| {
            let desc = if c.allow_control { "They can use the mouse and keyboard" } else { "Off: they can only watch" };
            self.cfg_row(ui, "Allow remote control", desc, MUTED, |c| &mut c.allow_control);
            divider(ui);
            self.cfg_row(ui, "Share clipboard", "Copy on one device, paste on the other", MUTED, |c| &mut c.clipboard);
            divider(ui);
            let (desc, col) = match &state.sound_error {
                Some(e) if c.sound => (format!("Not working: {e}"), RED),
                _ => ("They hear what this computer plays, not the microphone".to_string(), MUTED),
            };
            self.cfg_row(ui, "Share sound", &desc, col, |c| &mut c.sound);
            if crate::voice::SUPPORTED {
                divider(ui);
                self.cfg_row(ui, "Voice call", "They can talk through these speakers. Your microphone stays off until you press Talk", MUTED, |c| &mut c.voice);
            }
        });
        ui.add_space(GAP);
        card(ui, "Staying reachable", |ui| {
            if state.relay_url.is_empty() || state.relay_url.contains("127.0.0.1") {
                self.cfg_row(ui, "Share on the internet", "Connect from anywhere, not only this Wi-Fi", MUTED, |c| &mut c.tunnel);
                divider(ui);
            }
            let mut auto = self.autostart;
            if setting_row(ui, START_LABEL, "Opens minimized when you log in", MUTED, &mut auto) {
                match crate::install::set_autostart(auto) {
                    Ok(()) => self.autostart = crate::install::is_installed(),
                    Err(e) => self.flash(e, true),
                }
            }
            divider(ui);
            self.cfg_row(ui, "Keep this computer awake", "No sleep while AccessNow is open", MUTED, |c| &mut c.keep_awake);
            if c.keep_awake {
                divider(ui);
                let desc = if c.screen_on {
                    "Anyone near this computer can use it"
                } else {
                    "Off: the screen may turn off and lock while nobody is connected"
                };
                self.cfg_row(ui, "Keep the screen on and unlocked", desc, MUTED, |c| &mut c.screen_on);
            }
            #[cfg(windows)]
            if let Some(v) = self.lid_ac {
                divider(ui);
                let mut lid = v == 0;
                if setting_row(ui, "Keep working with the lid closed", "Only while plugged in. On battery the laptop still sleeps", MUTED, &mut lid) {
                    match crate::power::set_lid_action_ac(if lid { 0 } else { 1 }) {
                        Ok(()) => self.lid_ac = crate::power::lid_action_ac(),
                        Err(e) => self.flash(e, true),
                    }
                }
            }
        });
        ui.add_space(GAP);
        ui.label(small(concat!("AccessNow ", env!("CARGO_PKG_VERSION"))));
    }

    fn header(&mut self, ui: &mut egui::Ui, state: &crate::agent::UiState) {
        ui.horizontal(|ui| {
            let h = 26.0;
            let w = h * HEADER_LOGO_SIZE[0] as f32 / HEADER_LOGO_SIZE[1] as f32;
            ui.add(egui::Image::new((self.logo.id(), egui::vec2(w, h))).alt_text("AccessNow"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (txt, col) = match state.status.as_str() {
                    _ if self.voice.mic_on() => ("Microphone on", RED),
                    "online" if !state.sessions.is_empty() => ("In use", AMBER),
                    "online" => ("Ready", GREEN),
                    "offline" => ("Offline, retrying", AMBER),
                    "error" => ("Error", RED),
                    _ => ("Starting…", MUTED),
                };
                // right to left: text first gives "● text"
                ui.label(RichText::new(txt).size(13.5));
                dot(ui, col);
            });
        });
        if state.status == "error" && !state.detail.is_empty() {
            ui.add(egui::Label::new(RichText::new(&state.detail).color(RED).size(13.0)).wrap());
        }
        ui.add_space(GAP);
    }

    /// Short confirmation or error at the bottom, over the content, so nothing moves.
    fn toast(&mut self, ctx: &egui::Context) {
        self.msg.take_if(|m| m.2.elapsed() > Duration::from_secs(4));
        let Some((m, err, _)) = &self.msg else { return };
        egui::Area::new(egui::Id::unique("toast"))
            .order(egui::Order::Foreground)
            .interactable(false)
            .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -18.0))
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(if *err { DANGER } else { TEXT })
                    .corner_radius(10.0)
                    .inner_margin(egui::Margin::symmetric(14, 10))
                    .show(ui, |ui| {
                        ui.set_max_width(360.0);
                        ui.add(egui::Label::new(RichText::new(m).size(13.5).color(if *err { Color32::WHITE } else { INK })).wrap());
                    });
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
        let (id, password, setup_done) = {
            let c = self.cfg.read().unwrap();
            (c.id.clone(), c.password.clone(), c.setup_done)
        };
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BG).inner_margin(egui::Margin::symmetric(16, 14)))
            .show(ui, |ui| {
                let full = ui.max_rect();
                let w = full.width().min(COLUMN);
                let column = egui::Rect::from_min_size(egui::pos2(full.center().x - w / 2.0, full.top()), egui::vec2(w, full.height()));
                ui.scope_builder(egui::UiBuilder::new().max_rect(column), |ui| {
                    self.header(ui, &state);
                    self.sessions_card(ui, &state);
                    if setup_done {
                        if let Some(i) = segmented(ui, "tab", &["Connect", "Settings"], self.settings as usize) {
                            self.settings = i == 1;
                        }
                        ui.add_space(GAP);
                    }
                    egui::ScrollArea::vertical().id_salt(self.settings).auto_shrink(false).show(ui, |ui| {
                        #[cfg(target_os = "macos")]
                        self.mac_permissions_card(ui);
                        #[cfg(target_os = "linux")]
                        self.wayland_card(ui);
                        if !setup_done {
                            self.welcome_card(ui);
                        } else if self.settings {
                            self.settings_tab(ui, &state);
                        } else {
                            self.connect_card(ui, &state, &id);
                            ui.add_space(GAP);
                            self.access_card(ui, &id, &password);
                            ui.add_space(GAP);
                            ui.add(egui::Label::new(small("Closing this window stops sharing. Minimize it to stay reachable.")).wrap());
                        }
                        ui.add_space(6.0);
                    });
                });
            });
        self.toast(ui.ctx());
    }
}
