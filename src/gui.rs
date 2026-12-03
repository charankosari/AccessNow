//! Small desktop window for the host: ID, password, status, who is connected.
use eframe::egui::{self, Color32, RichText};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use crate::agent::Shared;
use crate::config::{pretty_id, random_password, Config};

pub struct App {
    cfg: Arc<RwLock<Config>>,
    ui: Shared,
    kill: tokio::sync::broadcast::Sender<()>,
    new_pw: String,
    msg: String,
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
}

pub fn run(cfg: Arc<RwLock<Config>>, ui: Shared, kill: tokio::sync::broadcast::Sender<()>, minimized: bool) -> Result<(), String> {
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("AccessNow – this computer")
            .with_inner_size([460.0, 680.0])
            .with_min_inner_size([380.0, 420.0]),
        ..Default::default()
    };
    eframe::run_native(
        "AccessNow",
        opts,
        Box::new(move |cc| {
            cc.egui_ctx.set_visuals(egui::Visuals::dark());
            Ok(Box::new(App { cfg, ui, kill, new_pw: String::new(), msg: String::new(), minimize: minimized, copied: None, qr: None, lid_ac: lid_ac(), autostart: crate::install::is_installed(), setup: (true, true, true) }))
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

impl App {
    fn copy_button(&mut self, ui: &mut egui::Ui, text: &str, small: bool) {
        let done = matches!(&self.copied, Some((t, at)) if t == text && at.elapsed() < Duration::from_secs(2));
        let label = if done { "Copied!" } else { "Copy" };
        let clicked = if small { ui.small_button(label).clicked() } else { ui.button(label).clicked() };
        if clicked {
            copy_text(ui.ctx(), text);
            self.copied = Some((text.to_string(), Instant::now()));
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        ui.ctx().request_repaint_after(Duration::from_millis(400));
        if std::mem::take(&mut self.minimize) {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        }
        let state = self.ui.lock().unwrap().clone();
        let (id, password, allow) = {
            let c = self.cfg.read().unwrap();
            (c.id.clone(), c.password.clone(), c.allow_control)
        };
        egui::CentralPanel::default().show(ui, |ui| {
          egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.add_space(6.0);
            ui.heading(RichText::new("AccessNow").size(24.0).strong());
            ui.label(RichText::new("Others can see and control this computer with the ID and password below.").weak());
            ui.add_space(10.0);

            // ---- first start: one-click setup of everything
            if !self.cfg.read().unwrap().setup_done {
                egui::Frame::group(ui.style())
                    .inner_margin(12.0)
                    .fill(Color32::from_rgb(23, 37, 84))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new("Welcome! Set up AccessNow").size(17.0).strong());
                        ui.label(RichText::new("Pick what you want, then press Finish. You can change all of this later below.").small());
                        ui.add_space(4.0);
                        ui.checkbox(&mut self.setup.0, "Share on the internet (free Cloudflare tunnel, no account, no cost)");
                        ui.checkbox(&mut self.setup.1, format!("{START_LABEL} (so it is always reachable)"));
                        ui.checkbox(&mut self.setup.2, "Keep this computer awake while AccessNow is open");
                        ui.add_space(4.0);
                        let b = egui::Button::new(RichText::new("Finish setup").color(Color32::WHITE).strong())
                            .fill(Color32::from_rgb(37, 99, 235));
                        if ui.add(b).clicked() {
                            if self.setup.1 && !self.autostart {
                                match crate::install::install() {
                                    Ok(_) => self.autostart = true,
                                    Err(e) => self.msg = e,
                                }
                            }
                            let mut c = self.cfg.write().unwrap();
                            c.tunnel = self.setup.0;
                            c.keep_awake = self.setup.2;
                            c.setup_done = true;
                            c.save();
                        }
                    });
                ui.add_space(10.0);
            }

            egui::Frame::group(ui.style()).inner_margin(12.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new("YOUR ID").small().weak());
                ui.horizontal(|ui| {
                    ui.label(RichText::new(pretty_id(&id)).size(28.0).strong().monospace());
                    self.copy_button(ui, &id, false);
                });
                ui.add_space(6.0);
                ui.label(RichText::new("PASSWORD").small().weak());
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&password).size(20.0).strong().monospace());
                    self.copy_button(ui, &password, false);
                    if ui.button("New").on_hover_text("Generate a new random password").clicked() {
                        let _ = self.cfg.write().unwrap().set_password(&random_password());
                    }
                });
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.new_pw).hint_text("set your own password").password(true).desired_width(170.0));
                    if ui.button("Set").clicked() {
                        match self.cfg.write().unwrap().set_password(self.new_pw.trim()) {
                            Ok(()) => { self.msg = "Password saved".into(); self.new_pw.clear(); }
                            Err(e) => self.msg = e,
                        }
                    }
                });
                if !self.msg.is_empty() { ui.label(RichText::new(&self.msg).small()); }
            });

            ui.add_space(10.0);
            let (color, label) = match state.status.as_str() {
                "online" => (Color32::from_rgb(34, 197, 94), "Ready – waiting for connections".to_string()),
                "connecting" => (Color32::GRAY, "Connecting…".to_string()),
                "offline" => (Color32::from_rgb(245, 158, 11), "Offline – retrying…".to_string()),
                "error" => (Color32::from_rgb(239, 68, 68), format!("Error: {}", state.detail)),
                s => (Color32::GRAY, s.to_string()),
            };
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
                ui.painter().circle_filled(rect.center(), 6.0, color);
                ui.label(label);
            });

            // ---- internet sharing ON / OFF (free Cloudflare tunnel)
            if !state.relay_url.contains("127.0.0.1") {
                // using your own relay server: the tunnel is not used
            } else {
                ui.add_space(8.0);
                egui::Frame::group(ui.style()).inner_margin(10.0).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let on = self.cfg.read().unwrap().tunnel;
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Share on the internet").strong());
                        let (txt, fill) = if on {
                            ("ON  – tap to turn off", Color32::from_rgb(22, 163, 74))
                        } else {
                            ("OFF – tap to turn on", Color32::from_rgb(82, 82, 91))
                        };
                        let b = egui::Button::new(RichText::new(txt).color(Color32::WHITE).strong()).fill(fill);
                        if ui.add(b).clicked() {
                            let mut c = self.cfg.write().unwrap();
                            c.tunnel = !on;
                            c.save();
                        }
                    });
                    let (txt, col) = match (on, state.tunnel.as_str()) {
                        (false, _) => ("Off – only devices on the same Wi-Fi can connect.", Color32::GRAY),
                        (true, "on") => ("On – reachable from anywhere with the address below.", Color32::from_rgb(34, 197, 94)),
                        (true, "error") => ("Could not start – check the internet connection. Retrying…", Color32::from_rgb(239, 68, 68)),
                        (true, _) => ("Starting… (a few seconds)", Color32::from_rgb(245, 158, 11)),
                    };
                    ui.label(RichText::new(txt).color(col).small());
                    ui.label(RichText::new("Free Cloudflare tunnel – no account, no card, no cost.").small().weak());
                });
            }

            ui.add_space(8.0);
            ui.label(RichText::new("OPEN THE VIEWER (ANY BROWSER, PHONE OR LAPTOP)").small().weak());
            let mut rows: Vec<(&str, String)> = Vec::new();
            if let Some(p) = &state.public_url { rows.push(("Internet", p.clone())); }
            if !state.relay_url.contains("127.0.0.1") { rows.push(("Relay", state.relay_url.clone())); }
            for u in &state.lan { rows.push(("Same Wi-Fi", u.clone())); }
            if rows.is_empty() { ui.label(RichText::new("…").weak()); }
            for (tag, url) in rows {
                let full = format!("{url}/?id={id}");
                let showing = self.qr.as_ref().is_some_and(|(t, _)| *t == full);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("{tag}:")).weak());
                    self.copy_button(ui, &full, true);
                    if ui.small_button(if showing { "Hide QR" } else { "QR" })
                        .on_hover_text("Scan with your phone camera to open this address")
                        .clicked()
                    {
                        self.qr = if showing { None } else { qr_texture(ui.ctx(), &full).map(|t| (full.clone(), t)) };
                    }
                    if ui.small_button("Open").clicked() {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(&full));
                    }
                });
                // the full address on its own line, wrapped and selectable
                ui.add(egui::Label::new(RichText::new(&full).monospace().color(ui.visuals().hyperlink_color)).wrap());
                if let Some((t, tex)) = &self.qr {
                    if *t == full {
                        ui.add(egui::Image::new((tex.id(), egui::vec2(220.0, 220.0))));
                    }
                }
                ui.add_space(4.0);
            }

            ui.add_space(12.0);
            if state.sessions.is_empty() {
                ui.label(RichText::new("No one is connected.").weak());
            } else {
                ui.label(RichText::new(format!("{} viewer(s) connected and can see this screen", state.sessions.len()))
                    .color(Color32::from_rgb(251, 191, 36)).strong());
                for (_, ip, since) in &state.sessions {
                    ui.label(format!("   {ip}  ·  {} min", since.elapsed().as_secs() / 60));
                }
            }

            // ---- remote control switch (clear ON / OFF)
            ui.add_space(12.0);
            egui::Frame::group(ui.style()).inner_margin(10.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let mut a = allow;
                    if ui.checkbox(&mut a, RichText::new("Allow remote control").strong()).changed() {
                        let mut c = self.cfg.write().unwrap();
                        c.allow_control = a;
                        c.save();
                    }
                    let (txt, col) = if allow {
                        ("ON – viewers can use mouse and keyboard", Color32::from_rgb(34, 197, 94))
                    } else {
                        ("OFF – viewers can only watch", Color32::from_rgb(245, 158, 11))
                    };
                    ui.label(RichText::new(txt).color(col).small());
                });

                let mut auto = self.autostart;
                if ui.checkbox(&mut auto, START_LABEL)
                    .on_hover_text("Start AccessNow automatically (minimized) when you log in, so this computer is always reachable.")
                    .changed()
                {
                    let r = crate::install::set_autostart(auto);
                    match r {
                        Ok(_) => self.autostart = crate::install::is_installed(),
                        Err(e) => self.msg = e,
                    }
                }

                let mut awake = self.cfg.read().unwrap().keep_awake;
                if ui.checkbox(&mut awake, "Keep this computer awake while AccessNow is open")
                    .on_hover_text("The computer will not go to sleep, so you can always reach it. The screen also stays on while someone is watching.")
                    .changed()
                {
                    let mut c = self.cfg.write().unwrap();
                    c.keep_awake = awake;
                    c.save();
                }

                #[cfg(windows)]
                if let Some(v) = self.lid_ac {
                    let mut lid = v == 0;
                    if ui.checkbox(&mut lid, "Keep working when the lid is closed (while plugged in)")
                        .on_hover_text("Changes the Windows setting \"When I close the lid\" for plugged-in use. On battery the laptop still sleeps.")
                        .changed()
                    {
                        match crate::power::set_lid_action_ac(if lid { 0 } else { 1 }) {
                            Ok(()) => self.lid_ac = crate::power::lid_action_ac(),
                            Err(e) => self.msg = e,
                        }
                    }
                }
            });

            ui.add_space(6.0);
            let btn = egui::Button::new(RichText::new("Disconnect everyone").color(Color32::WHITE))
                .fill(Color32::from_rgb(185, 28, 28));
            if ui.add_enabled(!state.sessions.is_empty(), btn).clicked() {
                let _ = self.kill.send(());
            }
            ui.add_space(4.0);
            ui.label(RichText::new("Closing this window stops sharing completely: no one can see or control this computer until you open AccessNow again.").small().weak());
          });
        });
    }
}
