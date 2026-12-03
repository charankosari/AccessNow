//! Web viewer files, compiled into the binary.
pub fn get(name: &str) -> Option<(&'static [u8], &'static str)> {
    Some(match name {
        "index.html" => (include_bytes!("../web/index.html"), "text/html; charset=utf-8"),
        "app.js" => (include_bytes!("../web/app.js"), "text/javascript; charset=utf-8"),
        "style.css" => (include_bytes!("../web/style.css"), "text/css; charset=utf-8"),
        "manifest.json" => (include_bytes!("../web/manifest.json"), "application/manifest+json"),
        "icon-192.png" => (include_bytes!("../web/icon-192.png"), "image/png"),
        "icon-512.png" => (include_bytes!("../web/icon-512.png"), "image/png"),
        "logo.png" => (include_bytes!("../web/logo.png"), "image/png"),
        _ => return None,
    })
}
