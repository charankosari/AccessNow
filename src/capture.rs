//! Screen capture, change detection and JPEG encoding.
//!
//! Only the parts of the screen that changed are sent. Once the screen is
//! still, one sharp (high quality, 4:4:4) frame is sent so text is crisp.
//!
//! Binary frame (big endian):
//!   u8 type=1 | u16 canvas_w | u16 canvas_h | u32 seq | u16 n_rects
//!   n_rects * ( u16 x | u16 y | u16 w | u16 h | u32 len | JPEG bytes )
use fast_image_resize::{images::Image, FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer};
use jpeg_encoder::{ColorType, Encoder, SamplingFactor};
use serde::Serialize;
use std::time::Instant;
use xcap::Monitor;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Preset {
    pub max_width: u32,
    pub quality: u8,
    pub fps: u32,
}

pub fn preset(name: &str) -> Preset {
    match name {
        // Fast: mobile data / weak Wi-Fi
        "speed" => Preset { max_width: 1600, quality: 60, fps: 30 },
        // Sharp: full native resolution, high quality (reading small text, zoomed in)
        "quality" => Preset { max_width: 7680, quality: 88, fps: 30 },
        // HD (default): crisp on phones and laptops, still light on bandwidth
        _ => Preset { max_width: 2560, quality: 78, fps: 30 },
    }
}

#[derive(Serialize, Clone, Debug)]
pub struct MonitorInfo {
    pub index: usize,
    pub label: String,
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Geom {
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
}

pub fn list_monitors() -> Vec<MonitorInfo> {
    #[cfg(target_os = "linux")]
    if crate::wayland::active() {
        if let Some(v) = wayland_monitors() {
            return v;
        }
    }
    let mons = Monitor::all().unwrap_or_default();
    mons.iter()
        .enumerate()
        .map(|(i, m)| {
            let primary = m.is_primary().unwrap_or(false);
            let name = m.friendly_name().or_else(|_| m.name()).unwrap_or_default();
            MonitorInfo {
                index: i,
                label: format!("Screen {}{}{}", i + 1, if primary { " (primary)" } else { "" },
                               if name.is_empty() { String::new() } else { format!(" – {name}") }),
                left: m.x().unwrap_or(0),
                top: m.y().unwrap_or(0),
                width: m.width().unwrap_or(0),
                height: m.height().unwrap_or(0),
            }
        })
        .collect()
}

/// Wayland: the screens shared through the portal (asks for them if that has not happened,
/// and waits a moment for an answer). None = not available, use the X11 list.
#[cfg(target_os = "linux")]
fn wayland_monitors() -> Option<Vec<MonitorInfo>> {
    use crate::wayland::{self, Status};
    wayland::ensure();
    let t = Instant::now();
    while wayland::status() == Status::Asking && t.elapsed().as_secs() < 3 {
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    let s = wayland::screens();
    (!s.is_empty()).then(|| {
        s.into_iter()
            .enumerate()
            .map(|(i, (left, top, width, height))| MonitorInfo {
                index: i,
                label: format!("Screen {}{}", i + 1, if i == 0 { " (primary)" } else { "" }),
                left,
                top,
                width,
                height,
            })
            .collect()
    })
}

/// Is the pointer part of the captured picture? (Linux Wayland, when the desktop draws it in.)
/// Then the viewer must not draw its own.
pub fn cursor_in_frame() -> bool {
    #[cfg(target_os = "linux")]
    if crate::wayland::active() {
        return crate::wayland::cursor_in_frame();
    }
    false
}

pub fn primary_index() -> usize {
    #[cfg(target_os = "linux")]
    if crate::wayland::active() {
        return 0; // the portal's list starts with the main screen
    }
    Monitor::all()
        .unwrap_or_default()
        .iter()
        .position(|m| m.is_primary().unwrap_or(false))
        .unwrap_or(0)
}

const BAND: u32 = 64;
const ALIGN: u32 = 8;

pub struct Capturer {
    pub monitor: usize,
    pub preset: Preset,
    pub max_width: Option<u32>,
    pub geom: Geom,
    monitors: Vec<Monitor>,
    prev: Vec<u8>,
    prev_size: (u32, u32),
    force_full: bool,
    refined: bool,
    last_change: Instant,
    seq: u32,
    resizer: Resizer,
    /// Wayland: number of the last PipeWire frame used (None = none yet)
    #[cfg(target_os = "linux")]
    wl_seq: Option<u64>,
}

impl Capturer {
    pub fn new() -> Self {
        Capturer {
            monitor: primary_index(),
            preset: preset("balanced"),
            max_width: None,
            geom: Geom::default(),
            monitors: Vec::new(),
            prev: Vec::new(),
            prev_size: (0, 0),
            force_full: true,
            refined: true,
            last_change: Instant::now(),
            seq: 0,
            resizer: Resizer::new(),
            #[cfg(target_os = "linux")]
            wl_seq: None,
        }
    }

    pub fn request_full(&mut self) {
        self.force_full = true;
    }

    pub fn set_monitor(&mut self, i: usize) {
        self.monitor = i;
        self.monitors.clear();
        self.force_full = true;
    }

    pub fn set_preset(&mut self, name: &str, max_width: Option<u32>) {
        self.preset = preset(name);
        self.max_width = max_width.filter(|w| *w >= 320);
        self.force_full = true;
    }

    /// Capture one frame. Returns None when nothing changed.
    pub fn capture(&mut self) -> Result<Option<Vec<u8>>, String> {
        let Some((geom, w, h, raw)) = self.grab()? else { return Ok(None) };
        self.process(geom, w, h, raw)
    }

    /// Wayland: the newest frame of the portal's video stream. None = no new frame since
    /// the last one and nothing more to send for it.
    #[cfg(target_os = "linux")]
    fn grab_wayland(&mut self) -> Result<Option<(Geom, u32, u32, Vec<u8>)>, String> {
        let screens = crate::wayland::screens();
        if self.monitor >= screens.len().max(1) {
            self.monitor = 0;
        }
        let Some((seq, f)) = crate::wayland::frame(self.monitor)? else {
            return Ok(None); // the first frame has not arrived yet
        };
        if self.wl_seq == Some(seq) && self.refined && !self.force_full {
            return Ok(None);
        }
        self.wl_seq = Some(seq);
        let (left, top, width, height) = screens.get(self.monitor).copied().unwrap_or((0, 0, f.width, f.height));
        // the pointer is placed in the compositor's (logical) coordinates, which can differ
        // from the stream's pixels with display scaling
        Ok(Some((Geom { left, top, width, height }, f.width, f.height, f.rgba.clone())))
    }

    fn grab(&mut self) -> Result<Option<(Geom, u32, u32, Vec<u8>)>, String> {
        #[cfg(target_os = "linux")]
        if crate::wayland::active() {
            return self.grab_wayland();
        }
        if self.monitors.is_empty() {
            self.monitors = Monitor::all().map_err(|e| e.to_string())?;
            if self.monitors.is_empty() {
                return Err("no monitors".into());
            }
        }
        if self.monitor >= self.monitors.len() {
            self.monitor = 0;
        }
        let mon = &self.monitors[self.monitor];
        let geom = Geom {
            left: mon.x().unwrap_or(0),
            top: mon.y().unwrap_or(0),
            width: mon.width().unwrap_or(0),
            height: mon.height().unwrap_or(0),
        };
        let shot = match mon.capture_image() {
            Ok(s) => s,
            Err(e) => {
                self.monitors.clear(); // display setup may have changed
                return Err(e.to_string());
            }
        };
        let (w, h) = (shot.width(), shot.height());
        Ok(Some((geom, w, h, shot.into_raw())))
    }

    fn process(&mut self, geom: Geom, w: u32, h: u32, raw: Vec<u8>) -> Result<Option<Vec<u8>>, String> {
        self.geom = geom;
        let mut max_w = self.preset.max_width;
        if let Some(m) = self.max_width {
            max_w = max_w.min(m);
        }
        let (cw, ch, img) = if w > max_w {
            let nh = ((h as u64 * max_w as u64) / w as u64).max(1) as u32;
            let src = Image::from_vec_u8(w, h, raw, PixelType::U8x4).map_err(|e| e.to_string())?;
            let mut dst = Image::new(max_w, nh, PixelType::U8x4);
            let opts = ResizeOptions::new()
                .resize_alg(ResizeAlg::Convolution(FilterType::CatmullRom))
                .use_alpha(false);
            self.resizer.resize(&src, &mut dst, &opts).map_err(|e| e.to_string())?;
            (max_w, nh, dst.into_vec())
        } else {
            (w, h, raw)
        };

        let now = Instant::now();
        if self.force_full || self.prev_size != (cw, ch) || self.prev.len() != img.len() {
            self.force_full = false;
            self.refined = false;
            self.last_change = now;
            let out = self.encode(&img, cw, ch, &[(0, 0, cw, ch)], self.preset.quality, false);
            self.prev = img;
            self.prev_size = (cw, ch);
            return Ok(Some(out));
        }

        let rects = dirty_rects(&self.prev, &img, cw, ch);
        if rects.is_empty() {
            if !self.refined && now.duration_since(self.last_change).as_millis() > 350 {
                self.refined = true;
                let q = (self.preset.quality + 14).min(95);
                return Ok(Some(self.encode(&img, cw, ch, &[(0, 0, cw, ch)], q, true)));
            }
            return Ok(None);
        }
        self.refined = false;
        self.last_change = now;
        let out = self.encode(&img, cw, ch, &rects, self.preset.quality, false);
        self.prev = img;
        Ok(Some(out))
    }

    fn encode(&mut self, img: &[u8], cw: u32, ch: u32, rects: &[(u32, u32, u32, u32)], q: u8, sharp: bool) -> Vec<u8> {
        self.seq = self.seq.wrapping_add(1);
        let mut out = Vec::with_capacity(64 * 1024);
        out.push(1u8);
        out.extend_from_slice(&(cw as u16).to_be_bytes());
        out.extend_from_slice(&(ch as u16).to_be_bytes());
        out.extend_from_slice(&self.seq.to_be_bytes());
        out.extend_from_slice(&(rects.len() as u16).to_be_bytes());
        let stride = cw as usize * 4;
        let mut tile = Vec::new();
        for &(x, y, w, h) in rects {
            let data: &[u8] = if (x, y, w, h) == (0, 0, cw, ch) {
                img
            } else {
                tile.clear();
                for row in y..y + h {
                    let s = row as usize * stride + x as usize * 4;
                    tile.extend_from_slice(&img[s..s + w as usize * 4]);
                }
                &tile
            };
            let mut jpg = Vec::with_capacity((w * h / 4) as usize);
            let mut enc = Encoder::new(&mut jpg, q);
            enc.set_sampling_factor(if sharp { SamplingFactor::R_4_4_4 } else { SamplingFactor::R_4_2_0 });
            if enc.encode(data, w as u16, h as u16, ColorType::Rgba).is_err() {
                continue;
            }
            out.extend_from_slice(&(x as u16).to_be_bytes());
            out.extend_from_slice(&(y as u16).to_be_bytes());
            out.extend_from_slice(&(w as u16).to_be_bytes());
            out.extend_from_slice(&(h as u16).to_be_bytes());
            out.extend_from_slice(&(jpg.len() as u32).to_be_bytes());
            out.extend_from_slice(&jpg);
        }
        out
    }
}

/// Changed regions, found per horizontal band and merged when cheap.
fn dirty_rects(prev: &[u8], cur: &[u8], w: u32, h: u32) -> Vec<(u32, u32, u32, u32)> {
    let stride = w as usize * 4;
    let mut bands: Vec<[u32; 4]> = Vec::new();
    let mut y0 = 0;
    while y0 < h {
        let y1 = (y0 + BAND).min(h);
        let (mut minx, mut maxx, mut miny, mut maxy) = (u32::MAX, 0u32, u32::MAX, 0u32);
        for y in y0..y1 {
            let s = y as usize * stride;
            let a = &prev[s..s + stride];
            let b = &cur[s..s + stride];
            if a == b {
                continue;
            }
            // first / last differing pixel in this row
            let first = a.chunks_exact(4).zip(b.chunks_exact(4)).position(|(p, q)| p[..3] != q[..3]);
            let Some(first) = first else { continue };
            let last = a.chunks_exact(4).zip(b.chunks_exact(4)).rposition(|(p, q)| p[..3] != q[..3]).unwrap_or(first);
            minx = minx.min(first as u32);
            maxx = maxx.max(last as u32 + 1);
            miny = miny.min(y);
            maxy = maxy.max(y + 1);
        }
        if minx != u32::MAX {
            bands.push([minx, miny, maxx, maxy]);
        }
        y0 = y1;
    }
    let mut merged: Vec<[u32; 4]> = Vec::new();
    for r in bands {
        if let Some(m) = merged.last_mut() {
            let u = [m[0].min(r[0]), m[1], m[2].max(r[2]), r[3]];
            let area = |q: &[u32; 4]| ((q[2] - q[0]) as u64) * ((q[3] - q[1]) as u64);
            if r[1] <= m[3] + BAND && area(&u) * 10 <= (area(m) + area(&r)) * 14 + 40960 {
                *m = u;
                continue;
            }
        }
        merged.push(r);
    }
    merged
        .into_iter()
        .map(|[x0, y0, x1, y1]| {
            let x0 = x0 / ALIGN * ALIGN;
            let y0 = y0 / ALIGN * ALIGN;
            let x1 = (x1.div_ceil(ALIGN) * ALIGN).min(w);
            let y1 = (y1.div_ceil(ALIGN) * ALIGN).min(h);
            (x0, y0, x1 - x0, y1 - y0)
        })
        .collect()
}
