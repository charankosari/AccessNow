//! Web viewer files, compiled into the binary.
pub fn get(name: &str) -> Option<(&'static str, &'static str)> {
    Some(match name {
        "index.html" => (include_str!("../web/index.html"), "text/html; charset=utf-8"),
        "app.js" => (include_str!("../web/app.js"), "text/javascript; charset=utf-8"),
        "style.css" => (include_str!("../web/style.css"), "text/css; charset=utf-8"),
        "manifest.json" => (include_str!("../web/manifest.json"), "application/manifest+json"),
        "icon.svg" => (include_str!("../web/icon.svg"), "image/svg+xml"),
        _ => return None,
    })
}
